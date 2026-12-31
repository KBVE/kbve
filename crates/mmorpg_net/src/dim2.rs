//! The 2D half, behind the `2d` feature: the protocol `apps/rareicon` speaks.
//! It declares its own [`Position`] rather than avian's, the 2D game running
//! no physics engine.

use bevy::ecs::query::QueryFilter;
use bevy::ecs::system::{StaticSystemParam, SystemParam};
use bevy::prelude::*;
use lightyear::input::native::prelude::ActionState;
use lightyear::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{Energy, Health, PlayerId, Strike, register_shared};
use rareicon_world::items::{AXE, HOE, PICKAXE, ROD, Slot, Stack, Wardrobe};
use rareicon_world::props::Taken;

/// Bumped whenever a type below changes shape or a rule both ends run changes
/// its answer, so netcode refuses a mismatched client at connect. Distinct
/// from [`crate::dim3::PROTOCOL_ID`].
pub const PROTOCOL_ID: u64 = 0x4B42_5645_5249_0054;

/// Where a body is, in world pixels: movement is continuous, and the grid is
/// only what collision is resolved against.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Position(pub Vec2);

/// World pixels per second. Replicated rather than derived: the client picks
/// a walk clip and a facing on the frame a body first appears.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Velocity(pub Vec2);

/// A body's walk as a straight line, sent in place of its position every tick
/// for a body the server walks itself. [`Gait::at`] is the same on either
/// end, and a new one is written only at a corner, a stop or a stair.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Gait {
    /// Where it was when this gait was set, in world pixels.
    pub from: Vec2,
    /// World pixels a second.
    pub velocity: Vec2,
    /// When this gait was set, in the world clock's seconds.
    pub since: f64,
}

impl Gait {
    /// Standing at `at` from `now`.
    pub fn still(at: Vec2, now: rareicon_world::WorldTime) -> Self {
        Gait {
            from: at,
            velocity: Vec2::ZERO,
            since: now.elapsed,
        }
    }

    /// Where it is at `now`.
    pub fn at(&self, now: rareicon_world::WorldTime) -> Vec2 {
        self.from + self.velocity * (now.elapsed - self.since).max(0.0) as f32
    }
}

pub use rareicon_world::structures::Storey;

/// One tick of intent from a client, never a position: the server owns where
/// a character ends up. No yaw; [`View`] says which way the keys point on the
/// ground.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct MoveIntent {
    /// Held this tick, toward +Y.
    pub up: bool,
    /// Held this tick, toward -Y.
    pub down: bool,
    /// Held this tick, toward -X.
    pub left: bool,
    /// Held this tick, toward +X.
    pub right: bool,
    /// Asking to run rather than walk. Asking only: running is paid for in
    /// energy, and whether there is any left is the server's to say. A client
    /// holding shift with an empty bar walks.
    pub run: bool,
    /// An ability the player asked to use this tick, if any.
    pub strike: Option<Strike>,
    /// How the client is looking, which turns the four keys onto the ground.
    pub view: View,
}

impl MoveIntent {
    /// The intent as a unit world-space direction; zero for opposed keys.
    pub fn to_world_dir(&self) -> Vec2 {
        let x = f32::from(self.right) - f32::from(self.left);
        let y = f32::from(self.up) - f32::from(self.down);
        self.view.ground(Vec2::new(x, y).normalize_or_zero())
    }
}

/// Something the player asked to do to a thing in the world. The wire's copy
/// of the client's `scenery::harvest::Deed`, which is built without this
/// crate offline; a client test holds the two alike.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Deed {
    /// Picking something that grew.
    Harvest,
    /// Picking up something that was alive.
    Collect,
    /// Working over the ground a dead thing left.
    Till,
    /// Felling a tree, which is a dozen blows rather than one.
    Chop,
    /// Breaking a stone, likewise.
    Mine,
    /// Stepping through a gate.
    Enter,
    /// Speaking to somebody the server walks: a villager.
    Talk,
    /// Casting a line into the water.
    Fish,
}

/// What a body has in hand, read off what it wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// An axe, for felling.
    pub axe: bool,
    /// A pickaxe, for breaking stone.
    pub pickaxe: bool,
    /// A hoe, for turning ground. Shares the pickaxe's hand.
    pub hoe: bool,
    /// A rod, for fishing. Shares the pickaxe's hand.
    pub rod: bool,
    /// A sword, without which a swing is bare. A wand in its hand is not one.
    pub sword: bool,
    /// The spell a wand in the sword's hand casts, if one is there.
    pub wand: Option<rareicon_world::spells::Spell>,
}

impl Held {
    /// What `wardrobe` puts in a body's hands.
    pub fn of(wardrobe: &Wardrobe) -> Held {
        let pick = wardrobe.get(Slot::Pick).map(|tool| tool.pick);
        Held {
            axe: wardrobe.get(Slot::Axe).is_some_and(|tool| tool.pick == AXE),
            pickaxe: pick == Some(PICKAXE),
            hoe: pick == Some(HOE),
            rod: pick == Some(ROD),
            sword: wardrobe
                .get(Slot::Sword)
                .is_some_and(|held| held.casts().is_none()),
            wand: wardrobe.get(Slot::Sword).and_then(|held| held.casts()),
        }
    }

    /// The hand whose tool `deed` is done with, and wears: none for one
    /// done bare-handed.
    pub fn hand(deed: Deed) -> Option<Slot> {
        match deed {
            Deed::Chop => Some(Slot::Axe),
            Deed::Mine | Deed::Till | Deed::Fish => Some(Slot::Pick),
            Deed::Harvest | Deed::Collect | Deed::Enter | Deed::Talk => None,
        }
    }

    /// Whether `deed` can be done with what is in hand.
    pub fn suits(self, deed: Deed) -> bool {
        match deed {
            Deed::Chop => self.axe,
            Deed::Mine => self.pickaxe,
            Deed::Till => self.hoe,
            Deed::Fish => self.rod,
            Deed::Harvest | Deed::Collect | Deed::Enter | Deed::Talk => true,
        }
    }
}

/// What a body wears, which everybody draws and the server reads its tools
/// off.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq, Reflect)]
pub struct Wearing(pub Wardrobe);

/// The server telling a client what one of its bodies carries.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Bagged {
    /// Which body: the player's own, or one of its companions.
    pub body: crate::TargetId,
    /// Every square, empty or holding a stack.
    pub slots: Vec<Option<Stack>>,
}

/// The server telling a client what its player has to spend, in copper,
/// whenever that changes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Pursed(pub u64);

/// A client asking for the garment in a square to be put on, swapping into
/// that square whatever was worn there: from `body`'s own bag, or a cart,
/// barrel or vault it has open.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct PutOn {
    /// Whose back.
    pub body: crate::TargetId,
    /// Where it is kept: `body`'s own bag, or a store it reaches.
    pub from: Store,
    /// Which square.
    pub square: u8,
    /// The slot it goes on: refused unless the garment is worn there.
    pub slot: Slot,
}

/// A client asking for the drink in a bag square to be drunk.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Sip {
    /// Who drinks it, from their own bag.
    pub body: crate::TargetId,
    /// Which square.
    pub square: u8,
}

/// A client asking for what one of its bodies wears in a slot to come off
/// into that body's bag, or a cart, barrel or vault it has open: dropped on
/// `into`, or wherever it fits.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct TakeOff {
    /// Whose back.
    pub body: crate::TargetId,
    /// Which slot.
    pub slot: Slot,
    /// Where it goes: `body`'s own bag, or a store it reaches.
    pub to: Store,
    /// Which square of `to`, if one was aimed at: empty, or holding a garment
    /// for the same slot to put on instead.
    pub into: Option<u8>,
}

/// A client offering some of a bag square to another player, which moves
/// nothing until that player takes it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct TradeOffer {
    /// Whose bag it would leave: the offerer's own body or a companion.
    pub body: crate::TargetId,
    /// The player offered it, whose own body would receive it.
    pub to: u64,
    /// Which square.
    pub square: u8,
    /// How many of it.
    pub count: u16,
}

/// A client taking or refusing what another player offered it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct TradeAnswer {
    /// The player whose offer this answers.
    pub from: u64,
    /// Whether it is taken.
    pub accept: bool,
}

/// The server telling a client what another player offers it, or that the
/// offer is gone.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Offered {
    /// The player offering.
    pub from: u64,
    /// What and how many; `None` once it is withdrawn, lapsed or answered.
    pub stack: Option<Stack>,
}

/// The server telling one client alone where its conversation stands. Numbers
/// are `bevy_kbve_dialogue::Book` numbers; the words are looked up on the
/// client.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Heard {
    /// The node it is at, or `None` once it is over.
    pub node: Option<u32>,
    /// What it offers there: the slot, and whether it can be taken.
    pub offers: Vec<(u8, bool)>,
    /// Who is speaking, on the first of a conversation only.
    pub who: Option<String>,
    /// What the `{{blank}}`s in its lines read as, on the first only: what
    /// the speaker knows that the words cannot, such as when a ship is due.
    pub words: Vec<(String, String)>,
}

/// A client answering its conversation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The choice in this slot.
    Take(u8),
    /// On from a line that waits for no choice.
    GoOn,
    /// Away from it.
    Leave,
}

/// A client's go at the lock on `door`: what the hand did and when, and
/// nothing about how it went. The server plays it back by
/// `rareicon_world::thievery::work_lock` with the pick in the bag and the
/// level in its ledger.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PickLock {
    /// The door or cart the lock is on.
    pub lock: rareicon_world::thievery::Lock,
    /// The presses or nudges, by the lock's mechanism.
    pub worked: rareicon_world::thievery::Worked,
}

/// A client's go at the purse of whoever stands at `at`. The server throws
/// the d20 by `rareicon_world::thievery::lift_purse`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct LiftPurse {
    /// Where the client saw the mark: a claim, which picks between those in
    /// reach and reaches nobody who is not.
    pub at: Vec2,
}

/// Asking to go into stealth, or to come out of it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sneak(pub bool);

pub use rareicon_world::quests::Journal;
pub use rareicon_world::thievery::{Sneaking, Wanted, Wary};

/// The server's ruling on a client's last attempt at a lock or a purse.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Thieved(pub rareicon_world::thievery::Outcome);

/// Told to a player the tick they fall: who felled them and what it cost.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Slain {
    /// The killer's name; none for a fall, or a killer gone before it was named.
    pub by: Option<String>,
    /// Stacks spilled from the bag where they fell.
    pub dropped: u16,
    /// Worn pieces that took a scorch's wear.
    pub worn: u8,
}

/// A client's ask to make the ProfessionDB action keyed `action` at the
/// station it stands by. The server finds the station, the level and the
/// bag itself, by `rareicon_world::craft`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Craft {
    /// The action's key.
    pub action: u32,
}

/// A client's ask to take cart `cart` by the shafts, or with `on` false to
/// let it go. The server finds the body, and whether its hands reach the
/// shafts, itself.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Hitch {
    /// The cart.
    pub cart: rareicon_world::transport::cart::CartId,
    /// Take hold, or let go.
    pub on: bool,
}

/// A client's hail to great door `door`'s warden by night. The server finds
/// the body and whether it is heard itself, and its warden calls the answer
/// back as a [`Saying`] everybody by the gate hears.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Hail {
    /// The great door, by its index.
    pub door: u16,
}

/// A client's ask to get into cart `cart`, or with `on` false to get out of
/// it. The server finds the body, its reach and a free seat itself.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Ride {
    /// The cart.
    pub cart: rareicon_world::transport::cart::CartId,
    /// Get in, or get out.
    pub on: bool,
}

/// Where a stack is kept: a body's bag, a cart's bed, a shop's shelf, or a
/// barrel.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Store {
    /// The bag of one of the asker's bodies.
    Body(crate::TargetId),
    /// A cart's bed.
    Cart(rareicon_world::transport::cart::CartId),
    /// A shop's shelf, by its house's south-west inside tile: an inn's
    /// larder or a store's drinks.
    Shop(IVec2),
    /// A barrel, or another laid piece that holds things.
    Vessel(rareicon_world::vessel::Vessel),
    /// A player's vault, reached at any bank: by the player whose it is.
    Vault(u64),
}

/// A client moving some of a square from one store to another, or to another
/// square of the same one: dropped on `into`, or wherever it fits. Between two
/// of its own bodies, they must stand within
/// [`rareicon_world::items::HAND_REACH`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Stow {
    /// Where it leaves.
    pub from: Store,
    /// Where it goes.
    pub to: Store,
    /// Which square of `from`.
    pub square: u8,
    /// How many of it.
    pub count: u16,
    /// Which square of `to`, if one was aimed at.
    pub into: Option<u8>,
}

/// A client setting down what is in a square of its own body's bag, a
/// barrel, at `at`: the server rules whether it may, and it is theirs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SetDown {
    /// Which square of the bag.
    pub square: u8,
    /// Where, in world pixels.
    pub at: Vec2,
}

/// A client putting `count` of a square of one of its bodies' bags down on
/// the ground at that body's feet.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct PutDown {
    /// Whose bag.
    pub body: crate::TargetId,
    /// Which square.
    pub square: u8,
    /// How many of it.
    pub count: u16,
}

/// A client picking up the stack lying with this id into the bag of the
/// body it drives.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct PickUp(pub u64);

/// A client picking back up an empty vessel of its own it set down.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct TakeUp(pub rareicon_world::vessel::Vessel);

/// A client buying what is offered for sale, a house or a town's charter,
/// standing at its front step.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Buy(pub rareicon_world::deed::Holding);

/// A client selling back what it holds, standing at its front step.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Sell(pub rareicon_world::deed::Holding);

/// A client opening a cart's bed or a shop's shelf to look in, or shutting
/// it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The cart or shop: never a body.
    pub store: Store,
    /// Open, or shut.
    pub open: bool,
}

/// The server telling a client what is in a cart or shop it has open, or
/// with no `slots` that it is shut to them: not theirs, or out of reach.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Laden {
    /// The cart or shop.
    pub store: Store,
    /// The player it belongs to, if anyone.
    pub owner: Option<u64>,
    /// Whether what is taken from it is paid for, at its row's price.
    pub sells: bool,
    /// Every square of its bed, while it is open to them.
    pub slots: Option<Vec<Option<Stack>>>,
}

/// The server's ruling on a client's last ask to make something: the action
/// it made, or why not. What it made is told as a [`Gathered`], and the bag
/// after as a [`Bagged`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Crafted(pub Result<u32, rareicon_world::craft::Lacking>);

impl Deed {
    /// How far from a thing it may be done, in world pixels: one table for
    /// the prompt that offers the deed and the server that checks it.
    pub fn reach(self) -> f32 {
        match self {
            // A trunk is wide, so the distance to its middle is longer for the
            // same arm. A stone is struck from closer than a flower is picked.
            Deed::Chop => 48.0,
            Deed::Mine => 20.0,
            // A line reaches past the bank.
            Deed::Fish => 48.0,
            Deed::Harvest | Deed::Collect | Deed::Till | Deed::Enter | Deed::Talk => 34.0,
        }
    }
}

/// How much further than [`Deed::reach`] the server will still allow: a
/// predicted body runs ahead of the server's copy. A tile is further than one
/// tick of a run covers.
pub const REACH_SLACK: f32 = 16.0;

/// A deed a client asked for, and where the thing it is aimed at stands: a
/// position, since a client's `Entity` names nothing the server knows.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct DeedRequest {
    /// What was asked for.
    pub deed: Deed,
    /// Where the thing stands, in world pixels: the foot of it, which is the
    /// same point the client measured its own reach against.
    pub at: Vec2,
}

impl DeedRequest {
    /// Whether a body at `standing` is near enough for this, measured with
    /// height as a blow is, so nothing is done from a deck to the ground.
    pub fn in_reach_from(&self, standing: Vec2, now: rareicon_world::WorldTime) -> bool {
        rareicon_world::structures::within(standing, self.at, self.deed.reach() + REACH_SLACK, now)
    }
}

/// A client saying a generated prop is gone. Apart from [`DeedRequest`],
/// which is one blow of the dozen it takes. The server checks it is there,
/// near, not yet taken, and has had its blows.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Took {
    /// Which deed finished it.
    pub deed: Deed,
    /// Where the thing stood, in world pixels.
    pub at: Vec2,
}

impl Took {
    /// Whether a body at `standing` is near enough to have finished this.
    pub fn in_reach_from(&self, standing: Vec2, now: rareicon_world::WorldTime) -> bool {
        rareicon_world::structures::within(standing, self.at, self.deed.reach() + REACH_SLACK, now)
    }
}

/// A client saying how many blows the tree it is felling has taken.
///
/// Ignored: the server counts blows itself and tells everybody with
/// [`Notched`]. Kept on the wire so an older client is not refused for it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Notch {
    /// The foot of the trunk, in world pixels.
    pub at: Vec2,
    /// Blows struck so far, by everybody this client knows of.
    pub blows: u32,
}

impl Notch {
    /// Whether a body at `standing` is near enough to be striking this.
    pub fn in_reach_from(&self, standing: Vec2, now: rareicon_world::WorldTime) -> bool {
        rareicon_world::structures::within(standing, self.at, Deed::Chop.reach() + REACH_SLACK, now)
    }
}

/// The server's count of blows a standing tree has taken, by the tile its
/// trunk stands on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Notched {
    /// The tile the trunk stands on, which is how the overlay names a tree.
    pub tile: IVec2,
    /// Blows struck so far, by everybody.
    pub blows: u32,
}

pub use rareicon_world::downed::Downed;
pub use rareicon_world::fauna::Creature;
pub use rareicon_world::sheet::NpcId;
pub use rareicon_world::status::{Afflicted, Condition};
pub use rareicon_world::view::View;

/// A creature the world grew. Replicated because where one has wandered to is
/// not derivable, and simulated only near somebody.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Beast {
    /// Its `docs/npcdb` row, which is the species and the sheet both.
    pub npc: NpcId,
    /// The tile it was generated on, which is the only name it has: it walks
    /// off that tile at once, so where it is says nothing about which one it
    /// is. The overlay keys a carcass by the same coordinate.
    pub born: IVec2,
    /// Which of its tile's slimes this is (see
    /// `rareicon_world::fauna::brood_of`), or which of its den's pack. Nought
    /// for anything else, and for the slime the tile grew.
    pub brood: u16,
}

impl Beast {
    /// One the world grew on `born`, of `kind`, picked by `roll`.
    pub fn grown(kind: Creature, roll: u32, born: IVec2, brood: u16) -> Beast {
        Beast {
            npc: rareicon_world::fauna::grown(kind, roll),
            born,
            brood,
        }
    }

    /// Which kind it is, off its row.
    pub fn kind(&self) -> Creature {
        rareicon_world::fauna::kind_of(self.npc).expect("a beast the world does not grow")
    }
}

/// On a creature the server says is asleep: the server runs the rule and
/// everybody else is told.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Asleep;

/// What somebody the server walks is saying, on their body while it is said:
/// everybody near hears it, each in their own locale.
#[derive(Component, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Saying {
    /// A [`rareicon_world::spoken::Line`]'s key.
    pub line: String,
    /// Each slot it fills, by name.
    pub args: Vec<(String, String)>,
}

impl From<rareicon_world::spoken::Line> for Saying {
    fn from(line: rareicon_world::spoken::Line) -> Self {
        Self {
            line: line.key,
            args: line.args,
        }
    }
}

impl From<&str> for Saying {
    fn from(key: &str) -> Self {
        rareicon_world::spoken::Line::new(key).into()
    }
}

/// On a creature the server says has shut its shell against somebody near.
/// The server's to rule on, the shell being armour. A turtle asleep is in its
/// shell without this.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Tucked;

/// On a creature the server says is out of its hole and fighting. Travelling
/// is not fighting: a worm merely walked somewhere goes underground.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Surfaced;

/// Whether a creature can be swung at at all, read by both ends. Not a worm
/// under the ground, nor one that sides with the players.
pub fn open_to_blows(npc: NpcId, surfaced: bool) -> bool {
    !npc.sides_with_players() && (!npc.has(rareicon_world::sheet::Trait::Burrows) || surfaced)
}

/// Marks a beast with its row's traits the moment it exists, at either end:
/// spawned by the server, or arriving by replication. See
/// `rareicon_world::marks`.
pub fn mark_beast(added: On<Add<Beast>>, beasts: Query<&Beast>, mut commands: Commands) {
    if let Ok(beast) = beasts.get(added.entity) {
        rareicon_world::marks::mark(&mut commands.entity(added.entity), beast.npc);
    }
}

/// How many blows a body the server swings for has begun, counted up and
/// never reset, and which way the last one went. A count, so a client that
/// missed the tick still plays the blow once; the aim, since only the server
/// knows what was struck.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Gnashed {
    /// Blows begun, wrapping.
    pub count: u16,
    /// From the striker to what it struck, on the ground, normalised.
    pub toward: Vec2,
}

impl Gnashed {
    /// One more blow, at whatever lies `toward`.
    pub fn swing(&mut self, toward: Vec2) {
        self.count = self.count.wrapping_add(1);
        self.toward = toward.normalize_or_zero();
    }
}

/// What time the world thinks it is, sent every [`HOUR_SENT`] seconds and on
/// arrival. Carries the tick it was read on, so a client works out the hour
/// of any tick exactly rather than from when the message arrived.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Hour {
    /// The clock at the end of `tick`.
    pub world: rareicon_world::WorldTime,
    /// The server's tick, as lightyear counts it.
    pub tick: u32,
    /// Held by the dev key: `world` whatever the tick.
    pub held: bool,
    /// What sky the world is under, so a client walks its own body through
    /// the weather the server does.
    pub sky: rareicon_world::weather::Sky,
}

/// Seconds of ticks past which two ends are not yet counting alike: an hour
/// is at most [`HOUR_SENT`] old, and a client that has not synced counts from
/// when it started.
const TICKS_APART_AT_MOST: f64 = 2.0 * HOUR_SENT as f64;

impl Hour {
    /// The hour at the end of tick `tick`, `over` seconds on, ticks `step`
    /// seconds apart. Ticks wrap, and a message is never half their range old.
    pub fn at(self, tick: u32, step: f64, over: f64) -> rareicon_world::WorldTime {
        if self.held {
            return self.world;
        }
        let ticks = f64::from(tick.wrapping_sub(self.tick) as i32);
        if (ticks * step).abs() > TICKS_APART_AT_MOST {
            return self.world;
        }
        rareicon_world::WorldTime {
            elapsed: self.world.elapsed + ticks * step + over,
        }
    }
}

/// The server telling a client its world is closing for an update: to every
/// link once, and to anybody who joins after. Seconds from sending, the two
/// ends sharing no wall clock.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Closing {
    /// Until the server closes every link, from when this was sent.
    pub in_secs: f32,
}

/// One of a war's soldiers, by the squad its commander orders it in.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Soldier {
    /// Which of the war's sides it fights for.
    pub side: u8,
    /// Which of its side's squads.
    pub squad: u8,
}

/// A commander's order: these squads of its own side to this spot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct March {
    /// Which squads, by [`Soldier::squad`].
    pub squads: Vec<u8>,
    /// Where to, on the ground.
    pub to: Vec2,
    /// Whether it goes after the march they are on rather than in its place.
    pub queued: bool,
    /// How they stand on the way and once there.
    pub shape: Shape,
    /// Which way they face once there; the way they went, if none.
    pub facing: Option<Vec2>,
    /// Whether they stop for a foe they meet on the way and fight it, and go
    /// on once it is beaten, rather than march past.
    pub engages: bool,
    /// Which of the enemy's they go at instead of to `to`, by
    /// [`Soldier::squad`], until it is gone: an attack that can be queued.
    pub foe: Option<u8>,
}

/// One stop of a squad's road.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum RoadStop {
    /// A march's end, on the ground.
    At(Vec2),
    /// This one of the enemy's, by [`Soldier::squad`], wherever it goes.
    Foe(u8),
}

pub use rareicon_world::array::Shape;

pub use rareicon_world::stance::SquadStance;

pub use rareicon_world::beat::BeatKind;

/// A commander's drawn line: these squads of its own side to walk it, round
/// and round, as `kind` says, until told otherwise.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Beat {
    /// Which squads, by [`Soldier::squad`].
    pub squads: Vec<u8>,
    /// The points drawn, in the order they were.
    pub stops: Vec<Vec2>,
    /// How they walk it.
    pub kind: BeatKind,
    /// Outposts of its own side a route takes as stops besides its points, by
    /// [`OutpostRoll::nth`]; none for any other line.
    #[serde(deserialize_with = "outposts_named")]
    pub outposts: Vec<u8>,
}

/// A route's outposts as they come off the wire: no more than a line keeps
/// stops, refused before they are all read rather than truncated after.
fn outposts_named<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<u8>, D::Error> {
    struct Named;
    impl<'de> serde::de::Visitor<'de> for Named {
        type Value = Vec<u8>;

        fn expecting(&self, said: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(said, "no more outposts than a line keeps stops")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
            let most = rareicon_world::beat::beating().stops;
            let mut named = Vec::new();
            while let Some(one) = seq.next_element::<u8>()? {
                if named.len() == most {
                    return Err(serde::de::Error::invalid_length(most + 1, &self));
                }
                named.push(one);
            }
            Ok(named)
        }
    }
    from.deserialize_seq(Named)
}

/// A squad's route went past an outpost its side has lost, or holds for want
/// of stops its side still has. Only to that squad's commander.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopLost {
    /// Which squad, by [`Soldier::squad`].
    pub squad: u8,
    /// Which outpost, by [`OutpostRoll::nth`].
    pub outpost: u8,
}

/// The enemy come over a border of a commander's side, and who was sent.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Crossed {
    /// Where the first of it was over.
    pub at: Vec2,
    /// Which of the enemy's, by [`Soldier::squad`].
    pub foe: u8,
    /// The squads keeping the border sent at it; none if all were busy.
    pub answered_by: Vec<u8>,
}

/// What a commander may tell squads besides where to go.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarWord {
    /// Go at this one of the enemy's, a squad or a general, by
    /// [`Soldier::squad`], wherever it goes.
    Attack(u8),
    /// Stand here and strike only what reaches you, whatever the stance.
    Hold,
    /// Keep by this general of your own side.
    Guard(u8),
    /// Fight this way from now on.
    Stance(SquadStance),
    /// Join this squad of your own side, by [`Soldier::squad`]: under its
    /// march if it is on one, or in a line on it where it stands.
    FallIn(u8),
    /// Leave off what you were told and stand where you have got to, by your
    /// stance.
    Stop,
}

/// A commander's word to these squads of its own side.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WarOrder {
    /// Which squads, by [`Soldier::squad`].
    pub squads: Vec<u8>,
    /// What they are told.
    pub word: WarWord,
}

/// How a war stands for one commander: who is still up on each side, and
/// whether it won once it is over.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarTally {
    /// The side this commander leads.
    pub side: u8,
    /// The commander's soldiers still up.
    pub ours: u16,
    /// The enemy still up.
    pub theirs: u16,
    /// Whether the commander won, once it is over.
    pub won: Option<bool>,
}

/// One of a side's generals, as its commander is told.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GeneralRoll {
    /// Which of the side's generals.
    pub nth: u8,
    /// Where they stand, seen or not.
    pub at: Vec2,
    /// Whether they are on their feet: their squads take orders only then.
    pub up: bool,
    /// Who they are, on the commander's screen.
    pub name: String,
}

/// One of a side's squads, as its commander is told.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SquadRoll {
    /// Which squad, by [`Soldier::squad`].
    pub squad: u8,
    /// Where its point is.
    pub at: Vec2,
    /// Bodies on their feet.
    pub standing: u8,
    /// How it is fighting.
    pub stance: SquadStance,
    /// Whether its heart has broken and it is running.
    pub broken: bool,
    /// What it was last told and is still about.
    pub doing: SquadDoing,
    /// Where its point ends the march its banner is on, or the enemy it is at,
    /// and each one held after it; empty off a banner. A banner walks straight
    /// from one to the next, so these are the whole of its road.
    pub road: Vec<RoadStop>,
}

/// What one of a side's squads is about, as its commander is told.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SquadDoing {
    /// Where it was sent, fighting by its stance: nothing is under way.
    #[default]
    Stand,
    /// On the march.
    March,
    /// Keeping to where it was sent, whatever comes near.
    Hold,
    /// Going at this one of the enemy's, by [`Soldier::squad`].
    Attack(u8),
    /// Keeping by this general of its own side.
    Guard(u8),
    /// Walking a line drawn for it.
    Beat(BeatKind),
}

/// What a commander knows of its own side, wherever the view stands: sight
/// follows the view, and a general out of it is no less there to be sent for.
/// Only to that commander, and only of its own side.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WarRoll {
    /// The field's middle, which a view is held round.
    pub field: Vec2,
    /// The side's generals, in order, dead ones too.
    pub generals: Vec<GeneralRoll>,
    /// The side's squads, in order.
    pub squads: Vec<SquadRoll>,
    /// Every outpost on the field, whoever holds it, in order.
    pub outposts: Vec<OutpostRoll>,
}

/// One of a war's outposts, as every commander is told.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct OutpostRoll {
    /// Which outpost, numbered across both sides.
    pub nth: u8,
    /// Where it stands.
    pub at: Vec2,
    /// The side that holds it.
    pub side: u8,
}

/// An outrider squad's report: it sees `foes` of the enemy on their feet,
/// about `at`. Only to its own commander, and only of what its side sees.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct WarSighting {
    /// Which squad tells it, by [`Soldier::squad`].
    pub squad: u8,
    /// How many of the enemy it sees.
    pub foes: u16,
    /// The middle of them.
    pub at: Vec2,
}

/// The world's clock as [`walk`] reads it, for what runs to a timetable --
/// a tower's lift. Each end keeps it from its own clock: the server's is the
/// clock, and a client's is slewed to it.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct Now(pub rareicon_world::WorldTime);

/// The server's clock stood still at this time, for the client's dev shot: a
/// host in the same process would go on sending its own.
#[derive(Resource, Clone, Copy, Debug)]
pub struct HeldHour(pub rareicon_world::WorldTime);

/// What sky the world is under, as the server holds it and each client is
/// told with the [`Hour`]: the forecast's, or one weather a match holds.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sky(pub rareicon_world::weather::Sky);

impl Sky {
    /// The weather at `now` under `sky`, and none where nobody keeps a sky: an
    /// app with no hours of its own, as a test's, stands in clear weather.
    pub fn over(
        sky: Option<&Sky>,
        now: rareicon_world::WorldTime,
    ) -> rareicon_world::weather::Weather {
        sky.map_or_else(Default::default, |sky| sky.0.at(now))
    }
}

/// Seconds between one [`Hour`] and the next. Both ends advance alike, so
/// this only corrects drift.
pub const HOUR_SENT: f32 = 5.0;

/// What a gathering paid, as the server decided it: sent only to the player
/// whose work, or whose companion's, it was.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Gathered {
    /// The profession the experience is in, by its ProfessionDB ref.
    pub skill: String,
    /// Experience earned.
    pub xp: u32,
    /// The player's whole experience in that profession, now. The server's
    /// count, so a client that reconnected agrees with it on the first pay.
    pub total: u64,
    /// Every item that came up, by its key, and how many.
    pub items: Vec<rareicon_world::yields::Item>,
    /// Where, in world pixels, so the gain is drawn at the work.
    pub at: Vec2,
}

/// Everywhere one chunk differs from what generation says: the only part of
/// the world that travels. Empty for a chunk nobody has touched.
///
/// [`Overlay`]: rareicon_world::Overlay
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Patch {
    /// Which chunk, in chunks.
    pub chunk: IVec2,
    /// What differs there. All empty means the chunk went back to what
    /// generation says, which a client has to be told as plainly as a change.
    pub bucket: Bucket,
    /// The things [`Bucket::covered`] names. The overlay holds each once,
    /// because one may cover tiles in two chunks, so a patch carries the
    /// copies its own chunk needs.
    pub placed: Vec<(PlacedId, Placed)>,
}

pub use rareicon_world::overlay::{Bucket, Made, Placed, PlacedId, Worked};

/// What a minion is made of: the ground it was raised out of.
pub use rareicon_world::terrain::Footing as Ground;

/// A minion somebody raised. Replicated, since two clients each walking their
/// own would not agree; with its owner, since it heels to, grows by and goes
/// with them.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Minion {
    /// What it was raised out of, which is what it is drawn as.
    pub ground: Ground,
    /// Whose it is: who it heels to, and who it goes with.
    pub owner: PlayerId,
    /// Whether it has risen: kept by its owner's company through its hour, it
    /// stays for good and fells trees, where one left alone crumbles.
    pub risen: bool,
}

/// How far from the caster a summon may land, in world pixels: `rareicon`'s
/// `actor::spell::ROOM`, three tiles, plus [`REACH_SLACK`].
pub const SUMMON_REACH: f32 = 64.0 + REACH_SLACK;

/// A summon a client asked for: where, and nothing else. The server reads the
/// [`Ground`] itself.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct SummonRequest {
    /// Where the thing should come up, in world pixels.
    pub at: Vec2,
}

impl SummonRequest {
    /// Whether a caster at `standing` could have raised this here.
    pub fn in_reach_from(&self, standing: Vec2, now: rareicon_world::WorldTime) -> bool {
        rareicon_world::structures::within(standing, self.at, SUMMON_REACH, now)
    }
}

/// How far a swing reaches, in world pixels:
/// `actor::combat::REACH_AT_LANDING` plus [`REACH_SLACK`]. A swing lands by
/// range alone, a facing the client sends being one the client chooses.
pub const SWING_REACH: f32 = 40.0 + REACH_SLACK;

/// The least time between two swings that both land, in seconds:
/// `actor::combat::SWING_TIME`. All that stops a client striking every tick.
pub const BETWEEN_SWINGS: f32 = 0.45;

/// What one swing takes off, in tenths of a point like every pool on the wire.
///
/// The adventurer's blow, off the shared sheet: whole with a weapon drawn, a
/// share of it bare, and half again from the rage slot.
pub fn swing_damage(strike: Strike) -> u16 {
    swing_damage_with(strike, 0)
}

/// [`swing_damage`] with a blade of `attack` whole points in hand, which a
/// bare swing gets nothing from.
pub fn swing_damage_with(strike: Strike, attack: u32) -> u16 {
    let blade = match strike.armed {
        true => attack * rareicon_world::sheet::SCALE,
        false => 0,
    };
    let worth = rareicon_world::sheet::PLAYER.swing(strike.armed) + blade;
    match strike.slot {
        RAGE_SLOT => rareicon_world::sheet::fury(worth) as u16,
        _ => worth as u16,
    }
}

/// What a body's blade and a draught's `edge` add to an armed blow, in whole
/// points: asked of every swing, whoever steers it or nobody does.
pub fn blow_worth(held: Option<&Wearing>, edge: u32) -> u32 {
    held.and_then(|held| held.0.get(rareicon_world::items::Slot::Sword))
        .map_or(0, |sword| sword.attack())
        + edge
}

/// An armed swing with nothing in the blade, which is the least a sword is.
pub static SWING_DAMAGE: std::sync::LazyLock<u16> =
    std::sync::LazyLock::new(|| rareicon_world::sheet::PLAYER.hit() as u16);

/// The bar's slots, counted the way [`Strike::slot`] counts them.
pub const SLASH_SLOT: u8 = 0;
/// Paid for out of rage rather than energy.
pub const RAGE_SLOT: u8 = 1;

/// What a strike costs in rage.
pub fn rage_cost(strike: Strike) -> u16 {
    match strike.slot {
        RAGE_SLOT => rareicon_world::sheet::RAGE_COST as u16,
        _ => 0,
    }
}

/// What a strike costs in energy: a rage blow is paid for in rage, so it
/// costs no breath at either end.
pub fn strike_cost(strike: Strike) -> u16 {
    match strike.slot {
        RAGE_SLOT => 0,
        _ => SWING_COST,
    }
}

/// Where no player may be struck, as a middle and a radius in world pixels.
/// The origin has to cover where `rareicon-server`'s `session` spreads who
/// joins, within 192 px.
pub const SANCTUARIES: [(Vec2, f32); 1] = [(Vec2::ZERO, 512.0)];

/// Whether a body at `at` is standing in a town; see [`sheltered`] for which
/// blows that refuses. Read by both ends.
pub fn in_sanctuary(at: Vec2) -> bool {
    SANCTUARIES
        .iter()
        .any(|(middle, reach)| at.distance(*middle) <= *reach)
}

/// Whether a blow from `from` on a body at `there` is refused for safe ground:
/// either end in a town, unless the body is a creature. A town keeps people
/// off each other; nothing alone keeps a slime out of one, and a slime that
/// bites somebody in a town has to be one they can hit back.
pub fn sheltered(from: Vec2, there: Vec2, creature: bool) -> bool {
    !creature && (in_sanctuary(from) || in_sanctuary(there))
}

/// The name a player's blow is aimed at a body by, and `None` for one none of
/// them lands on. A player fights players, companions and creatures.
pub fn open_to_players(
    id: Option<&PlayerId>,
    companion: Option<&Companion>,
    beast: Option<&Beast>,
) -> Option<crate::TargetId> {
    match (id, companion, beast) {
        (_, Some(companion), _) => Some(crate::TargetId::Companion {
            owner: companion.owner.0,
            slot: companion.slot,
        }),
        (Some(id), None, _) => Some(crate::TargetId::Player(id.0)),
        // By the tile it grew on, which is the only name it has.
        (None, None, Some(beast)) => Some(crate::TargetId::Beast(
            beast.born.x,
            beast.born.y,
            beast.brood,
        )),
        (None, None, None) => None,
    }
}

/// What a swing costs the body throwing it, in energy:
/// `actor::combat::SWING_COST`. Refused outright rather than half-paid for.
pub const SWING_COST: u16 = 16 * SCALE as u16;

/// What one blow of an axe costs, in energy: `scenery::chop::AXE_COST`, which
/// a companion felling alone pays as well.
pub const AXE_COST: u16 = 12 * SCALE as u16;

/// What one blow of `deed` costs whoever throws it, in energy. `None` is free,
/// as a pick and a picked flower are offline.
pub fn blow_cost(deed: Deed) -> Option<u16> {
    match deed {
        Deed::Chop => Some(AXE_COST),
        _ => None,
    }
}

/// Takes `cost` out of a pool that can afford it, or takes nothing and says
/// no. Refused outright rather than half-paid, for [`SWING_COST`]'s reason.
///
/// A body with no pool is not asked: it has nothing to be short of.
pub fn pay(energy: Option<&mut Energy>, cost: u16) -> bool {
    let Some(energy) = energy else {
        return true;
    };
    if energy.current < cost {
        return false;
    }
    energy.spend(cost);
    true
}

/// How much later than now a client draws every body but its own, at the
/// least: its interpolation floor, and what the server rewinds a strike by
/// on top of half the striker's round trip.
pub const DRAWN_LATE: std::time::Duration = std::time::Duration::from_millis(100);

/// Whether a swing from `from` could have landed on a body at `target`:
/// within [`SWING_REACH`], measured with height and held to
/// [`Level::fights`](rareicon_world::structures::Level::fights).
pub fn swing_lands(
    from: &rareicon_world::structures::Level,
    target: &rareicon_world::structures::Level,
    now: rareicon_world::WorldTime,
) -> bool {
    // Steel does not cross the lip of a height: a player's reach clears a rim
    // and a face, and struck down from one what stood below could not answer.
    from.fights(target)
        && rareicon_world::structures::apart_on(from.at, from.storey, target.at, target.storey, now)
            <= SWING_REACH
        && !from.steel_stopped(target)
}

/// Somebody's companion, and where in their line it walks. Replicated with
/// its owner, for [`Minion`]'s reason.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Companion {
    /// Whose it is: who it follows, and who it goes with.
    pub owner: PlayerId,
    /// Which place in the line, which decides where it stands. See [`station`].
    pub slot: u8,
}

/// Which spell a body is casting: the world crate's list, whose rows both
/// ends rule by.
pub use rareicon_world::spells::Spell;

/// A client asking to cast.
///
/// A question, as a [`Strike`] is. The caster's screen begins it at once,
/// because a cast that waited a round trip would feel broken.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct CastRequest {
    /// What is being cast.
    pub spell: Spell,
    /// Which way it is aimed: where a thrown spell flies, and which way the
    /// caster is turned for any other.
    pub toward: Vec2,
    /// Who it is laid on, for a spell that lands on a friend. `None` is the
    /// caster.
    pub on: Option<crate::TargetId>,
}

/// What a body is casting, so every client can draw it: [`Toiling`] for
/// spells.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Casting {
    /// Which spell, since each is drawn its own way.
    pub spell: Spell,
    /// How long the cast runs, in seconds. Carried so a watching client holds
    /// the pose for as long as the casting one does, rather than guessing from
    /// a table of its own that would drift from the caster's.
    pub seconds: f32,
    /// Which way the body is turned for it.
    pub toward: Vec2,
    /// Bumped on every cast, so a second one is told from the first still
    /// running -- the reason [`Toiling`] counts blows.
    pub cast: u8,
}

/// A body under a Holy Shield, so every screen draws the ward and not only the
/// caster's.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Blessed;

/// A thrown spell in flight, which the server flies and every other screen
/// draws. Its [`Position`] is where it is.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Thrown {
    /// Which spell, for its art.
    pub spell: Spell,
    /// Which way it flies.
    pub toward: Vec2,
}

/// What a body is working at, so every client can draw it: a companion's work
/// is decided on the server.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Toiling {
    /// Which of the deeds, since each has its own clip.
    pub deed: Deed,
    /// Which way the body is turned to do it; the work is not always in the
    /// direction it last walked.
    pub toward: Vec2,
    /// Bumped on every blow. A swing is one shot of an animation, so a client
    /// needs to know that a second one began rather than that the first is
    /// still going.
    pub blow: u8,
}

/// Where the server is walking a body it steers itself, and how close counts
/// as there, so its owner's prediction stops where the server does. What is
/// done on arrival is [`Toiling`]'s.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Errand {
    /// The work, in world pixels.
    pub at: Vec2,
    /// How far short of it the body stops.
    pub reach: f32,
}

/// How near the reach a body has to be to count as there, in world pixels.
///
/// A step cut to the reach lands on it only in exact arithmetic, and one that
/// was steered round a stone comes in at an angle and closes on it for ever.
const ARRIVES_WITHIN: f32 = 0.5;

impl Errand {
    /// `by` cut short so a step from `at` stops at reach rather than past it,
    /// the same cut the server makes.
    pub fn stride(&self, at: Vec2, by: Vec2) -> Vec2 {
        by.clamp_length_max((self.at.distance(at) - self.reach).max(0.0))
    }

    /// Whether a body at `at` is there.
    pub fn arrived(&self, at: Vec2) -> bool {
        self.at.distance(at) <= self.reach + ARRIVES_WITHIN
    }
}

/// The one body of a party its player is steering. Replicated, because every
/// body a player owns is predicted for them, and "predicted and mine" names
/// all three.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Driven;

/// Asking to steer a different body in your own party, by its own slot, which
/// does not change as the line reorders. On [`crate::GameChannel`], being
/// asked once.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TakeOver {
    /// Which of your own to drive.
    pub slot: u8,
}

/// How each companion fights; see `rareicon_world::stance`.
pub use rareicon_world::stance::Stance;

/// Asking to set how your companions fight, on [`crate::GameChannel`] for
/// [`TakeOver`]'s reason.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetStance {
    /// Which companion, by [`Companion::slot`], or `None` for all of them.
    pub slot: Option<u8>,
    /// What it is to be.
    pub stance: Stance,
}

/// The slot the body a player joined as goes by: the leader's place in
/// [`FORMATION`] only while that body is the one driven.
pub const OWN_BODY: u8 = 0;

/// The line a party walks in, and the two marks a follower stops and sets off
/// at. Re-exported: the game walks it offline without this crate.
pub use rareicon_world::line::{FORMATION, HOLDS_STATION, LEAVES_STATION};

/// Where the body in `slot` should stand, behind `leader`.
///
/// A slot is a `u8` on the wire and an index off it, which is the whole of
/// what this adds to [`rareicon_world::line::station`].
pub fn station(leader: Vec2, slot: u8) -> Vec2 {
    rareicon_world::line::station(leader, slot as usize)
}

/// How near a minion stands to whoever raised it, in world units, on both
/// ends.
pub const HEEL: f32 = 26.0;

/// World pixels per second. Both ends integrate the same intent with these,
/// so two copies would rubber-band.
pub use rareicon_world::sheet::{RUN_SPEED, SNEAK_SPEED, WALK_SPEED};

/// A world's own walk and sprint, in place of [`WALK_SPEED`] and [`RUN_SPEED`].
/// Set alike on a server and its client, or they disagree on every step.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// World pixels a second at a walk.
    pub walk: f32,
    /// And at a sprint.
    pub run: f32,
}

impl Pace {
    /// The eight-way adventurer's, which Adventure plays at.
    pub const ADVENTURER: Pace = Pace {
        walk: rareicon_world::sheet::ADVENTURER_WALK_SPEED,
        run: rareicon_world::sheet::ADVENTURER_RUN_SPEED,
    };
}

const _: () = assert!(RUN_SPEED > WALK_SPEED);

/// What running costs, in energy a second: `actor::vitals::SPRINT_COST`,
/// which a client test holds to this.
pub const SPRINT_COST: f32 = 14.0 * SCALE as f32;

/// How much is needed to break into a run at all: without a floor an emptied
/// runner flickers. Asked of a runner too, so one rule serves both ends.
pub const SPRINT_FLOOR: u16 = 12 * SCALE as u16;

/// How long after the last stride before any of it comes back, in seconds.
///
/// `actor::vitals::CATCH_BREATH`. What it stops is a sprint being free in
/// bursts: run, stop for a step, run again.
pub const CATCH_BREATH: f32 = 0.8;

/// How fast it comes back, as a share of the whole pool a second.
///
/// The standing and walking rates from `actor::vitals`. Sitting is not here: it
/// is something the player commits to and the wire has no word for it yet.
pub const STANDING_RECOVERY: f32 = 0.06;

/// The same, for a body that is walking it off rather than standing still.
pub const WALKING_RECOVERY: f32 = 0.02;

/// How long since a body last ran. Not replicated, both ends counting the
/// same pause, but rewound with a rollback like [`Cadence`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Breath {
    rested: f32,
}

/// The whole points `per_second` comes to on `tick`, from the tick number
/// alone so neither end keeps a remainder. Integer arithmetic: a float
/// product drifts once ticks run into the millions.
pub fn whole_on(per_second: f32, tick: u32) -> u16 {
    let milli = (per_second * 1000.0).round().max(0.0) as u64;
    let per = u64::from(crate::TICK_HZ) * 1000;
    let upto = |tick: u64| tick * milli / per;
    let now = u64::from(tick);
    (upto(now) - upto(now.saturating_sub(1))) as u16
}

/// The tick a rule is being run for: lightyear's, rewound with a replay. A
/// world without it -- a test -- counts its own fixed steps.
pub fn tick_of(timeline: Option<&LocalTimeline>, time: &Time<Fixed>) -> u32 {
    match timeline {
        Some(timeline) => timeline.tick().0,
        None => (time.elapsed_secs_f64() * f64::from(crate::TICK_HZ)).round() as u32,
    }
}

/// What one tick of movement needs of a body. [`Health`] is optional: a
/// minion has none.
type Walking = (
    &'static ActionState<PlayerInput>,
    Option<&'static Health>,
    &'static mut Position,
    &'static mut Velocity,
    // Both optional together: a body with no pool walks and runs the way
    // everything did before energy was on the wire.
    Option<&'static mut Energy>,
    Option<&'static mut Breath>,
    Has<Downed>,
    Has<Sneaking>,
    // Optional so a body nobody gave a floor walks as though on the one where
    // it stands: see `structures::step`.
    Option<&'static mut Storey>,
    Option<&'static Planted>,
    Option<&'static rareicon_world::transport::cart::Riding>,
);

/// Applies one tick of intent to the bodies `F` selects.
///
/// The walker's footprint, far smaller than the sprite so a body is not stopped a width from
/// everything. The client's own collision uses the same number; see `actor::solid`.
pub const FEET: f32 = 3.5;

/// The fall rule, which is the terrain's: the offline client has no `mmorpg_net` linked and falls
/// down the same walls by the same numbers.
pub use rareicon_world::height::{FALL_HURT_PER_TILE, FALL_SPEED, fall_hurt};
pub use rareicon_world::sheet::SCALE;

/// One function, added to `FixedUpdate` on both ends: the server runs it over
/// every body, the client over the one marked [`Predicted`]. `FixedUpdate`
/// because lightyear re-runs it in a rollback.
///
/// A dead or downed body does not walk. `T` is each end's record of what has
/// been felled and mined; `()` is generation untouched.
pub fn walk<F: QueryFilter + 'static, T: SystemParam + 'static>(
    mut bodies: Query<Walking, F>,
    time: Res<Time<Fixed>>,
    (timeline, pace): (Option<Res<LocalTimeline>>, Option<Res<Pace>>),
    (now, sky): (Option<Res<Now>>, Option<Res<Sky>>),
    taken: StaticSystemParam<T>,
    moved: Query<&rareicon_world::transport::cart::CartPose>,
    laid: Query<&rareicon_world::vessel::Laid>,
) where
    for<'w, 's> T::Item<'w, 's>: Taken,
{
    let step = time.delta_secs();
    let carts = rareicon_world::transport::cart::standing(moved);
    let now = now.map_or_else(rareicon_world::WorldTime::default, |now| now.0);
    let tick = tick_of(timeline.as_deref(), &time);
    let weather = Sky::over(sky.as_deref(), now);
    let (walk_speed, run_speed) =
        pace.map_or((WALK_SPEED, RUN_SPEED), |pace| (pace.walk, pace.run));

    for (
        input,
        health,
        mut position,
        mut velocity,
        energy,
        breath,
        down,
        sneaking,
        storey,
        planted,
        riding,
    ) in bodies.iter_mut()
    {
        let held = planted.is_some_and(|planted| planted.holds(tick));
        if down || health.is_some_and(Health::is_dead) {
            // Cleared rather than left: velocity is what picks the animation,
            // and a corpse holding the last one runs on the spot.
            if velocity.0 != Vec2::ZERO {
                velocity.0 = Vec2::ZERO;
            }
            continue;
        }

        // In a cart, it sits where the cart carries it, whatever its keys say.
        if let Some(riding) = riding
            && let Some((pose, _)) = carts.get(usize::from(riding.cart.0))
        {
            if velocity.0 != Vec2::ZERO {
                velocity.0 = Vec2::ZERO;
            }
            position.0 = rareicon_world::transport::cart::seat(*pose, riding.seat);
            continue;
        }

        let was = storey
            .as_deref()
            .copied()
            .unwrap_or_else(|| rareicon_world::structures::storey_at(position.0));
        // Aboard, the ground under it is a long way down: nothing of it --
        // rock, mound, trunk -- is in the way, and the ship carries it.
        if was == rareicon_world::structures::Storey::ABOARD {
            let then = rareicon_world::WorldTime {
                elapsed: now.elapsed - f64::from(step),
            };
            let carried = rareicon_world::structures::ride(position.0, was, then, now);
            let intent = match input.0 {
                PlayerInput::Move(intent) if !held => intent,
                _ => MoveIntent::default(),
            };
            let pace = if sneaking { SNEAK_SPEED } else { walk_speed };
            let wanted = intent.to_world_dir() * pace;
            if let (Some(mut energy), Some(mut breath)) = (energy, breath) {
                let mut pool = *energy;
                breathe(
                    &mut pool,
                    &mut breath,
                    false,
                    wanted != Vec2::ZERO,
                    tick,
                    step,
                );
                energy.set_if_neq(pool);
            }
            let (to, on) = rareicon_world::structures::step_on(
                carried,
                carried + wanted * step,
                was,
                FEET,
                now,
            );
            let walked = walked(to - carried, step);
            if velocity.0 != walked {
                velocity.0 = walked;
            }
            position.0 = to;
            if let Some(mut storey) = storey {
                storey.set_if_neq(on);
            }
            continue;
        }

        // A body inside rock, off a spawn, a teleport or a correction, comes
        // down the wall. What the drop costs is applied by whoever owns the
        // body's health.
        if let Some(drop) = rareicon_world::height::fall(position.0) {
            if velocity.0 != Vec2::ZERO {
                velocity.0 = Vec2::ZERO;
            }
            position.0 = position.0.move_towards(drop.to, FALL_SPEED * step);
            continue;
        }

        let intent = match input.0 {
            PlayerInput::Move(intent) if !held => intent,
            // A dropped tick stops the character rather than repeating the
            // last one. A stalled client should stand still, not run on.
            _ => MoveIntent::default(),
        };

        // Asked for with shift and paid for in energy: on an empty bar it
        // walks.
        let going = intent.to_world_dir() != Vec2::ZERO;
        let running = intent.run && going && !sneaking && breathing(energy.as_deref());
        let speed = match (running, sneaking) {
            (true, _) => run_speed,
            (false, true) => SNEAK_SPEED,
            (false, false) => walk_speed,
        };
        let wanted = intent.to_world_dir()
            * speed
            * rareicon_world::wade::pace_share(position.0, was, weather);

        // And the pool moves, on the same tick and by the same rule at both
        // ends. Not skipped for a body standing still: standing still is how
        // it comes back.
        if let (Some(mut energy), Some(mut breath)) = (energy, breath) {
            let mut pool = *energy;
            breathe(&mut pool, &mut breath, running, going, tick, step);
            energy.set_if_neq(pool);
        }

        let from = position.0;
        if wanted != Vec2::ZERO {
            // Through the terrain rule rather than straight onto the position: the server rules on
            // the step and the client predicts the same one, so a cliff has to stop both or a
            // player walks into rock on their own screen and is dragged back out by the next
            // correction.
            position.0 = rareicon_world::height::slide(position.0, wanted * step, FEET);
            // And out of a gate's mound, for the same reason one tick later: the rock around a
            // gate was known only to the client that draws it, so everything the server walks --
            // a companion, a beast -- went straight through it.
            position.0 = rareicon_world::gates::clear_of_mounds(position.0, FEET, intent.view);
            // And by anything built: out of its stone, onto its lift only when the car is there
            // to step onto, and kept on its deck once up.
            let (to, on) = rareicon_world::structures::step_on(from, position.0, was, FEET, now);
            position.0 = to;
            if let Some(mut storey) = storey {
                storey.set_if_neq(on);
            }
            // And off the trees and stones, where every client draws it stopped at the bark.
            position.0 = rareicon_world::props::clear_of_props(position.0, FEET, &*taken);
            // And out of a cart's bed and wheels, standing or pulled.
            position.0 = rareicon_world::transport::cart::clear_of_carts(
                position.0,
                FEET,
                carts.iter().copied(),
            );
            // And round a barrel set down.
            position.0 =
                rareicon_world::vessel::clear_of_laid(position.0, FEET, || on, laid.iter());
        }
        // Written every tick, including when it is zero, and what the step
        // came to rather than what the keys asked: a body pressed against a
        // wall would else run on the spot.
        let walked = walked(position.0 - from, step);
        if velocity.0 != walked {
            velocity.0 = walked;
        }
    }
}

/// The velocity a step of `moved` over `step` seconds came to; nought for a
/// step the rules took all of, or a hair of.
fn walked(moved: Vec2, step: f32) -> Vec2 {
    let velocity = match step > 0.0 {
        true => moved / step,
        false => Vec2::ZERO,
    };
    match velocity.length_squared() < STOOD * STOOD {
        true => Vec2::ZERO,
        false => velocity,
    }
}

/// Slower than this, in world pixels a second, a body is standing: what is
/// left of a step a wall took is a rounding, not a walk.
const STOOD: f32 = 1.0;

/// Whether a body has the wind to run.
///
/// One question of a runner and a walker alike -- see [`SPRINT_FLOOR`] for why
/// that differs from the offline rule and why it is the one to keep.
pub fn breathing(energy: Option<&Energy>) -> bool {
    energy.is_none_or(|energy| energy.current >= SPRINT_FLOOR)
}

/// The fastest a body goes and still counts as walking: a walk, with the room a
/// follower is given to close a gap. Past it, it is running and pays for it.
pub const STILL_A_WALK: f32 = WALK_SPEED * 1.15;

/// [`breathe`] for a body nobody's keys drive, read off its velocity: settled
/// before anything is spent and replicated, so both ends decide alike.
pub fn breathe_at(energy: &mut Energy, breath: &mut Breath, velocity: Vec2, tick: u32, step: f32) {
    let running = velocity.length() > STILL_A_WALK;
    breathe(energy, breath, running, velocity != Vec2::ZERO, tick, step);
}

/// Spends energy on running and gives it back on anything else, a whole point
/// at a time on the ticks [`whole_on`] says.
pub fn breathe(
    energy: &mut Energy,
    breath: &mut Breath,
    running: bool,
    going: bool,
    tick: u32,
    step: f32,
) {
    if running {
        breath.rested = 0.0;
        energy.spend(whole_on(SPRINT_COST, tick));
        return;
    }

    // A pause before any of it comes back, or a sprint is free in bursts.
    breath.rested += step;
    if breath.rested < CATCH_BREATH {
        return;
    }
    let share = if going {
        WALKING_RECOVERY
    } else {
        STANDING_RECOVERY
    };
    energy.restore(whole_on(share * f32::from(energy.max), tick));
}

/// How long since a body last threw a swing, and whether it threw one on this
/// tick. Not replicated, but rewound: a replay would else refuse the swing it
/// is replaying.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Cadence {
    rested: f32,
    thrown: bool,
}

impl Default for Cadence {
    /// Rested, or a body's first swing waits out a cooldown it never earned.
    fn default() -> Self {
        Cadence {
            rested: BETWEEN_SWINGS,
            thrown: false,
        }
    }
}

impl Cadence {
    /// Whether this tick's strike was committed to and paid for. Whatever
    /// resolves the blow reads this rather than the input, so an unpaid strike
    /// cannot land.
    pub fn thrown(&self) -> bool {
        self.thrown
    }
}

/// A body mid-blow, whose feet are held until the blow's clip has played.
/// [`walk`] asks [`Planted::holds`] by tick rather than presence, so a
/// client's replay neither holds the ticks before a blow nor loses one.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Planted {
    from: u32,
    ticks: u32,
}

impl Planted {
    /// Held from `tick` for `seconds`, the length of the blow's clip.
    pub fn new(tick: u32, seconds: f32) -> Self {
        Planted {
            from: tick,
            ticks: (seconds * f32::from(crate::TICK_HZ)).ceil() as u32,
        }
    }

    /// A swing's, a wand's included: the clip both play.
    pub fn swing(tick: u32) -> Self {
        Planted::new(tick, BETWEEN_SWINGS)
    }

    /// Whether the feet are held on `tick`.
    pub fn holds(&self, tick: u32) -> bool {
        tick.wrapping_sub(self.from) < self.ticks
    }
}

/// Takes [`Planted`] off a body whose blow has played out. The server's alone:
/// a client keeps the stamp, since a replay may walk back into the blow.
pub fn unplant(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
    planted: Query<(Entity, &Planted)>,
) {
    let tick = tick_of(timeline.as_deref(), &time);
    for (who, planted) in planted.iter() {
        if !planted.holds(tick) {
            commands.entity(who).remove::<Planted>();
        }
    }
}

type Swinging = (
    Entity,
    &'static ActionState<PlayerInput>,
    (Option<&'static Health>, Has<Downed>),
    Option<&'static mut Energy>,
    Option<&'static mut crate::Rage>,
    &'static mut Cadence,
);

/// Commits to the strike in each body's input and charges [`SWING_COST`] for
/// it, hit or miss. Refused below the cost before the cooldown is asked, so
/// an empty body is not held to a cadence for a blow it never threw.
pub fn swing<F: QueryFilter + 'static>(
    mut commands: Commands,
    mut bodies: Query<Swinging, F>,
    time: Res<Time<Fixed>>,
    timeline: Option<Res<LocalTimeline>>,
) {
    let step = time.delta_secs();
    let tick = tick_of(timeline.as_deref(), &time);

    for (who, input, (health, down), energy, mut rage, mut cadence) in bodies.iter_mut() {
        cadence.thrown = false;
        cadence.rested = (cadence.rested + step).min(BETWEEN_SWINGS);

        let PlayerInput::Move(MoveIntent {
            strike: Some(strike),
            ..
        }) = input.0
        else {
            continue;
        };
        let cost = strike_cost(strike);
        // An honest client asks for a tick after it dies; and one on the
        // ground, which can neither walk nor cast, swings at nothing either.
        if down || health.is_some_and(Health::is_dead) {
            continue;
        }
        if energy.as_deref().is_some_and(|pool| pool.current < cost) {
            continue;
        }
        // A rage blow is paid for in rage, and a body with none to pay with
        // throws none.
        let fury = rage_cost(strike);
        if fury > 0 && rage.as_deref().is_none_or(|pool| pool.current < fury) {
            continue;
        }
        // A tick early is soon enough: the client times a swing by its frames
        // and this by whole ticks, and fourteen of those is past the 0.45 s a
        // client already let go -- a swing drawn there landed nothing and slid.
        if cadence.rested + step < BETWEEN_SWINGS {
            continue;
        }

        cadence.rested = 0.0;
        cadence.thrown = true;
        commands.entity(who).insert(Planted::swing(tick));
        if let Some(mut energy) = energy {
            energy.spend(cost);
        }
        if let Some(rage) = rage.as_deref_mut() {
            rage.spend(fury);
        }
    }
}

/// The input lightyear ships each tick.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub enum PlayerInput {
    /// Keys held this tick.
    Move(MoveIntent),
    /// No input. The default, and what a dropped tick is treated as rather
    /// than repeating the last one -- a stalled client should stop, not run on.
    #[default]
    Idle,
}

impl bevy::ecs::entity::MapEntities for PlayerInput {
    fn map_entities<M: EntityMapper>(&mut self, _mapper: &mut M) {
        // No entity references travel in an input.
    }
}

/// Registers everything both ends of the 2D game must agree on.
///
/// Added by the server and by the client, from the same crate, because the two
/// disagreeing is the failure this crate exists to prevent.
pub struct ProtocolPlugin;

impl Plugin for ProtocolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(lightyear::input::native::prelude::InputPlugin::<PlayerInput>::default());

        register_shared(app);

        // Predicted for the owner, interpolated for everybody else; the
        // targets are `session`'s. Not for a body sent its [`Gait`] instead.
        app.component::<Position>()
            .replicate_filtered::<Without<Gait>>()
            .predict()
            .with_rollback_condition(position_differs)
            .add_correction_fn(decay_position_error)
            .add_interpolation_with(lerp_position);
        app.component::<Gait>().replicate();
        app.component::<Velocity>()
            .replicate()
            .predict()
            .with_rollback_condition(velocity_follows_position)
            .add_interpolation_with(lerp_velocity);
        // Predicted with the position it goes with, so stepping off a car is
        // one rollback. Blended by taking the newer.
        app.component::<Storey>()
            .replicate()
            .predict()
            .add_interpolation_with(|_, other, _| other);

        // Local to each end, and a no-op on the server, which never rolls back.
        app.local_rollback::<Breath>();
        app.local_rollback::<Cadence>();

        // Deeds. On [`crate::GameChannel`] rather than in the per-tick input:
        // a deed is a fact asked once and answered once, not a sample of what
        // is held down, and losing one is a flower that never got picked
        // rather than a frame of walking nobody notices.
        app.register_message::<DeedRequest>()
            .add_direction(NetworkDirection::ClientToServer);

        // The world's creatures. Interpolated rather than predicted, like a
        // minion and for the same reason: nobody's keys drive one.
        app.component::<Beast>().replicate();
        app.add_observer(mark_beast);

        // The conditions the server is ticking, venom and a bleed alike,
        // replicated as health is, to the bodies health reaches.
        app.component::<Afflicted>().replicate();

        // A body on the ground and the time it has left, which the server
        // counts and every screen draws.
        app.component::<Downed>().replicate();

        // And whether one is asleep, which the server alone decides. Not
        // predicted: it turns twice a day off a clock, not off anybody's keys.
        app.component::<Asleep>().replicate();

        // And whether one has shut itself up against somebody, for the same
        // reason.
        app.component::<Tucked>().replicate();

        // And what a villager is saying, which the server chose.
        app.component::<Saying>().replicate();

        // And what of the world's buildings the server has changed from the
        // rows: a lot's layout, corner, facing and style, or a town's style.
        // Ids and numbers alone; each end raises the building from them.
        app.component::<rareicon_world::estate::Swapped>()
            .replicate();
        app.component::<rareicon_world::estate::WaySwapped>()
            .replicate();
        app.component::<rareicon_world::bridge::BridgeSwapped>()
            .replicate();
        app.component::<rareicon_world::generated::Grew>()
            .replicate();

        // And which towns have fallen from their rows' holders, and to whom.
        app.component::<rareicon_world::faction::Fallen>()
            .replicate();

        // And which doors stand open, the server opening each for the bodies
        // it is hung for: every great door, and a house's only while it is
        // shut or locked at rest, so its thousands of open doors send nothing.
        app.component::<rareicon_world::great_doors::DoorOpen>()
            .replicate();

        // And where every cart taken up stands, and whose hands are on it:
        // one never moved stands where its row lays it, and sends nothing.
        app.component::<rareicon_world::transport::cart::CartPose>()
            .replicate();

        // And every vessel a player set down, which is theirs.
        app.component::<rareicon_world::vessel::Laid>().replicate();
        app.component::<rareicon_world::lying::Lying>().replicate();
        app.component::<rareicon_world::deed::Deed>().replicate();

        // And what each farm field was last sown with: how far it has grown
        // is the clock's, the same on both ends.
        app.component::<rareicon_world::farming::Sown>().replicate();

        // And whether one is up and fighting, which the server alone decides
        // for the same reason.
        app.component::<Surfaced>().replicate();

        // A trooper in its warship's hold, and one coming down out of it: the
        // glide sent once, as it began, and drawn off the clock every end
        // already holds.
        app.component::<rareicon_world::airdrop::Embarked>()
            .replicate();
        app.component::<rareicon_world::airdrop::Descent>()
            .replicate();

        // The bite count, blended the way `Toiling` is and for the same
        // reason: it is a tally, not a position.
        app.component::<Gnashed>()
            .replicate()
            .add_interpolation_with(|_, other, _| other);

        // The clock, on the same channel as the rest of what the world says
        // about itself.
        app.register_message::<Hour>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Closing>()
            .add_direction(NetworkDirection::ServerToClient);

        // What a deed finished. On the same channel as the deed itself, so an
        // outcome cannot arrive before the attempt that earned it.
        app.register_message::<Took>()
            .add_direction(NetworkDirection::ClientToServer);

        // And the answer, the other way: what the world no longer agrees with
        // generation about. On the same channel as the deed that caused it, so
        // a client cannot see the patch before the claim that earned it.
        app.register_message::<Patch>()
            .add_direction(NetworkDirection::ServerToClient);

        // And what it paid, on the same channel, so the patch that took the
        // stone away is not overtaken by what came out of it.
        app.register_message::<Gathered>()
            .add_direction(NetworkDirection::ServerToClient);

        // A felling half done, both ways, on the same channel as the blows.
        app.register_message::<Notch>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Notched>()
            .add_direction(NetworkDirection::ServerToClient);

        // Summoning, on the same channel and for the same reason: a
        // ritual is asked once and answered once.
        app.register_message::<CastRequest>()
            .add_direction(NetworkDirection::ClientToServer);

        app.register_message::<SummonRequest>()
            .add_direction(NetworkDirection::ClientToServer);

        // And what the summoning leaves behind. Interpolated rather than
        // predicted: nobody's keys drive a minion, so there is nothing to
        // predict and nothing to roll back -- it is somebody else's body
        // as far as every client is concerned, including its owner's.
        app.component::<Minion>().replicate();

        // A war: who is whose, what the commander orders, how it stands.
        app.component::<Soldier>().replicate();
        app.register_message::<March>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<WarOrder>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Beat>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Crossed>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<WarTally>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<WarRoll>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<WarSighting>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<StopLost>()
            .add_direction(NetworkDirection::ServerToClient);

        // Taking over one of your own.
        app.register_message::<TakeOver>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<PutOn>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Sip>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Bagged>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<TakeOff>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<TradeOffer>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<TradeAnswer>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Offered>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Heard>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Reply>()
            .add_direction(NetworkDirection::ClientToServer);

        // Thievery, on the same channel as a deed: an attempt is asked once
        // and answered once.
        app.register_message::<PickLock>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<LiftPurse>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Sneak>()
            .add_direction(NetworkDirection::ClientToServer);
        // Predicted for `Driven`'s reason: the walk rule reads it on the body
        // its owner predicts, and a sneak drawn at full pace is rolled back.
        app.component::<Sneaking>().replicate().predict();
        app.component::<Wary>().replicate();
        app.component::<Wanted>().replicate();
        app.component::<Journal>().replicate();
        app.register_message::<Thieved>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Slain>()
            .add_direction(NetworkDirection::ServerToClient);

        // Making at a station, asked once and answered once.
        app.register_message::<Craft>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Crafted>()
            .add_direction(NetworkDirection::ServerToClient);

        // A gate hailed by night; its warden answers aloud.
        app.register_message::<Hail>()
            .add_direction(NetworkDirection::ClientToServer);

        // A cart taken by the shafts or let go, asked; the answer is its pose.
        app.register_message::<Hitch>()
            .add_direction(NetworkDirection::ClientToServer);
        // And got into or out of, asked; the answer is the seat on the body,
        // predicted for `Driven`'s reason: the walk rule reads it.
        app.register_message::<Ride>()
            .add_direction(NetworkDirection::ClientToServer);
        app.component::<rareicon_world::transport::cart::Riding>()
            .replicate()
            .predict()
            .add_interpolation_with(|_, other, _| other);
        // A cart's bed, opened, loaded and unloaded.
        app.register_message::<Look>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Stow>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<SetDown>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<TakeUp>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<PutDown>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<PickUp>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Buy>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Sell>()
            .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<Laden>()
            .add_direction(NetworkDirection::ServerToClient);
        app.register_message::<Pursed>()
            .add_direction(NetworkDirection::ServerToClient);
        app.component::<Wearing>().replicate();

        // And how they fight, both ways: asked for, and the answer on the
        // body. Predicted for `Driven`'s reason, so the owner's bar reads it.
        app.register_message::<SetStance>()
            .add_direction(NetworkDirection::ClientToServer);
        app.component::<Stance>().replicate().predict();

        // Where a commander's view stands.
        app.register_message::<crate::view::ViewAt>()
            .add_direction(NetworkDirection::ClientToServer);

        // Predicted as well as replicated: replication alone puts this on the
        // confirmed entity, never the predicted one the keys look for, and
        // neither steering nor swapping works.
        app.component::<Driven>().replicate().predict();

        // Registered as `Velocity` is, to reach predicted and interpolated
        // bodies alike. Blended by taking the newer, being discrete.
        app.component::<Toiling>()
            .replicate()
            .predict()
            .add_interpolation_with(|_, other, _| other);

        // Predicted because only the predicting end reads it, and replication
        // alone leaves it on the confirmed entity -- see `Driven`.
        app.component::<Errand>().replicate().predict();

        // And a cast, which is the same shape of fact as a blow.
        app.component::<Casting>()
            .replicate()
            .predict()
            .add_interpolation_with(|_, other, _| other);
        app.component::<Blessed>().replicate();
        app.component::<Thrown>().replicate();

        // And the party. Interpolated for the same reason a minion is:
        // nobody's keys drive a companion, including its owner's, so there is
        // nothing to predict and nothing a rollback could correct.
        app.component::<Companion>().replicate();
    }
}

/// Clears what lightyear kept of a body's prediction once this client stops
/// predicting it: its timeline switch moves the markers and leaves the
/// histories, which would put a body taken over again back to the moment it
/// was let go.
///
/// Every component registered with `predict()` above.
pub fn forget_prediction(trigger: On<Remove<Predicted>>, mut commands: Commands) {
    commands.entity(trigger.entity).try_remove::<(
        (
            PredictionHistory<Position>,
            PredictionHistory<Velocity>,
            PredictionHistory<Storey>,
            PredictionHistory<Toiling>,
            PredictionHistory<Casting>,
            PredictionHistory<Breath>,
            PredictionHistory<Cadence>,
        ),
        (
            PredictionHistory<Energy>,
            PredictionHistory<crate::Rage>,
            PredictionHistory<Sneaking>,
            PredictionHistory<Stance>,
            PredictionHistory<Driven>,
            PredictionHistory<Errand>,
            PredictionHistory<rareicon_world::transport::cart::Riding>,
        ),
        (
            ConfirmedHistory<Energy>,
            ConfirmedHistory<crate::Rage>,
            ConfirmedHistory<Sneaking>,
            ConfirmedHistory<Stance>,
            ConfirmedHistory<Driven>,
            ConfirmedHistory<Errand>,
        ),
    )>();
}

/// Straight between two sent positions: a spline would guess at a bend the
/// player never made.
fn lerp_position(start: Position, other: Position, t: f32) -> Position {
    Position(start.0.lerp(other.0, t))
}

/// Under half a pixel is float noise between two ends running one rule, and
/// rolling back over it replays ticks to arrive where the body already was.
const ROLLBACK_EPSILON: f32 = 0.5;

/// A correction further than this is a teleport -- a respawn, a door -- and is
/// shown as one rather than slid across the map.
pub const SNAP_DISTANCE: f32 = 64.0;

/// Never by itself. The server eases velocity a tick behind the predicting
/// end, so comparing it was four in five of all rollbacks;
/// [`position_differs`] decides.
fn velocity_follows_position(_confirmed: &Velocity, _predicted: &Velocity) -> bool {
    false
}

fn position_differs(confirmed: &Position, predicted: &Position) -> bool {
    confirmed.0.distance_squared(predicted.0) > ROLLBACK_EPSILON * ROLLBACK_EPSILON
}

/// `start` is no error and `keep` is how much of `error` survives this frame.
fn decay_position_error(start: Position, error: Position, keep: f32) -> Position {
    if error.0.length_squared() > SNAP_DISTANCE * SNAP_DISTANCE {
        return start;
    }
    Position(start.0.lerp(error.0, keep))
}

impl Diffable<Position> for Position {
    fn base_value() -> Self {
        Position::default()
    }

    fn diff(&self, new: &Self) -> Position {
        Position(new.0 - self.0)
    }

    fn apply_diff(&mut self, delta: &Position) {
        self.0 += delta.0;
    }
}

/// The same for velocity, which is what picks the walk animation and the
/// facing. Snapping it is a figure that changes direction a frame before it
/// changes course.
fn lerp_velocity(start: Velocity, other: Velocity, t: f32) -> Velocity {
    Velocity(start.0.lerp(other.0, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A gait's body is where its walk has taken it, and never behind where
    /// the gait was set.
    #[test]
    fn a_gait_is_where_its_walk_has_taken_it() {
        let set = rareicon_world::WorldTime { elapsed: 10.0 };
        let gait = Gait {
            from: Vec2::new(100.0, 50.0),
            velocity: Vec2::new(30.0, 0.0),
            since: set.elapsed,
        };
        let later = rareicon_world::WorldTime { elapsed: 12.0 };
        assert_eq!(gait.at(later), Vec2::new(160.0, 50.0));
        let earlier = rareicon_world::WorldTime { elapsed: 9.0 };
        assert_eq!(gait.at(earlier), gait.from);
        assert_eq!(Gait::still(gait.from, set).at(later), gait.from);
    }

    #[test]
    fn a_route_naming_more_outposts_than_a_line_keeps_is_refused_at_decode() {
        let most = rareicon_world::beat::beating().stops;
        let route = |outposts: usize| Beat {
            squads: vec![0],
            stops: Vec::new(),
            kind: BeatKind::Route,
            outposts: (0..outposts as u8).collect(),
        };
        let kept = route(most);
        let bytes = postcard::to_allocvec(&kept).unwrap();
        assert_eq!(postcard::from_bytes::<Beat>(&bytes).unwrap(), kept);
        let bytes = postcard::to_allocvec(&route(most + 1)).unwrap();
        assert!(
            postcard::from_bytes::<Beat>(&bytes).is_err(),
            "an over-long list of outposts was read"
        );
    }

    #[test]
    fn the_protocol_id_matches_the_shape_this_module_replicates() {
        assert_eq!(
            PROTOCOL_ID, 0x4B42_5645_5249_0054,
            "a replicated type changed shape without the protocol id moving"
        );
    }

    /// A body let go of keeps what interpolation reads and nothing that would
    /// restore it from the era it left: a history `Driven` came back from the
    /// second time a companion was taken over put it back to being let go.
    #[test]
    fn a_body_let_go_of_forgets_its_prediction() {
        let mut app = App::new();
        app.add_observer(forget_prediction);
        let body = app
            .world_mut()
            .spawn((
                Predicted,
                PredictionHistory::<Position>::default(),
                PredictionHistory::<Driven>::default(),
                ConfirmedHistory::<Position>::default(),
                ConfirmedHistory::<Driven>::default(),
                ConfirmedHistory::<Energy>::default(),
            ))
            .id();
        app.world_mut().entity_mut(body).remove::<Predicted>();
        app.world_mut().flush();

        let body = app.world().entity(body);
        assert!(
            body.contains::<ConfirmedHistory<Position>>(),
            "interpolation lost what it reads"
        );
        assert!(!body.contains::<PredictionHistory<Position>>());
        assert!(!body.contains::<PredictionHistory<Driven>>());
        assert!(!body.contains::<ConfirmedHistory<Driven>>());
        assert!(!body.contains::<ConfirmedHistory<Energy>>());
    }

    /// The hour of a tick of the client's own, from one the server named:
    /// the fixed step a tick on, wrapping, and never moved while held.
    #[test]
    fn an_hour_is_worked_out_for_any_tick() {
        let step = 1.0 / f64::from(crate::TICK_HZ);
        let said = Hour {
            world: rareicon_world::WorldTime { elapsed: 1000.0 },
            tick: u32::MAX - 5,
            held: false,
            sky: Default::default(),
        };
        assert_eq!(said.at(u32::MAX - 5, step, 0.0).elapsed, 1000.0);
        assert_eq!(said.at(u32::MAX - 5, step, 0.01).elapsed, 1000.01);
        let later = said.at(
            (u32::MAX - 5).wrapping_add(u32::from(crate::TICK_HZ)),
            step,
            0.0,
        );
        assert!((later.elapsed - 1001.0).abs() < 1e-9, "{}", later.elapsed);
        let before = said.at(u32::MAX - 15, step, 0.0);
        assert!(before.elapsed < 1000.0);
        let held = Hour { held: true, ..said };
        assert_eq!(held.at(100, step, 0.5).elapsed, 1000.0);
    }

    /// A client on a menu counts its own ticks from when it started, nothing
    /// to do with the server's: until they sync, the hour is the one said.
    #[test]
    fn an_hour_is_not_reckoned_from_a_tick_not_yet_synced() {
        let step = 1.0 / f64::from(crate::TICK_HZ);
        let said = Hour {
            world: rareicon_world::WorldTime { elapsed: 600.0 },
            tick: 40,
            held: false,
            sky: Default::default(),
        };
        let eight_minutes = 40 + 8 * 60 * crate::TICK_HZ as u32;
        assert_eq!(said.at(eight_minutes, step, 0.01).elapsed, 600.0);
    }

    /// What a gathering paid crosses as keys, a few bytes an item, and lands
    /// as the same keys.
    #[test]
    fn a_gathering_crosses_as_keys() {
        use rareicon_world::items::item;
        let paid = Gathered {
            skill: "mining".into(),
            xp: 8,
            total: 16,
            items: vec![(item::STONE, 1), (item::EMERALD, 2)],
            at: Vec2::new(3.0, 4.0),
        };
        let bytes = postcard::to_allocvec(&paid).unwrap();
        assert_eq!(postcard::from_bytes::<Gathered>(&bytes).unwrap(), paid);
        let one = postcard::to_allocvec(&(item::DIAMOND, u16::MAX)).unwrap();
        assert!(one.len() <= 6, "an item took {} bytes", one.len());
    }

    /// An attempt crosses as presses alone and its ruling comes back whole.
    #[test]
    fn a_thievery_attempt_crosses_as_its_presses() {
        use rareicon_world::great_doors::{DoorId, Hung};
        use rareicon_world::thievery::{LockTier, Outcome, PickTier, Picked};
        let asked = PickLock {
            lock: rareicon_world::thievery::Lock::Door(DoorId::House(Hung {
                storey: 1,
                tile: IVec2::new(-40, 12),
                along_x: false,
            })),
            worked: rareicon_world::thievery::Worked::Threaded {
                nudges: vec![rareicon_world::thievery::Nudge {
                    at: 400,
                    step: rareicon_world::thievery::Step::Right,
                }],
                ended: 1_900,
            },
        };
        let bytes = postcard::to_allocvec(&asked).unwrap();
        assert_eq!(postcard::from_bytes::<PickLock>(&bytes).unwrap(), asked);
        let ruled = Thieved(Outcome::Lock(
            LockTier::Sturdy,
            PickTier::Iron,
            Picked::Slipped {
                set: 2,
                broke: true,
            },
        ));
        let bytes = postcard::to_allocvec(&ruled).unwrap();
        assert_eq!(postcard::from_bytes::<Thieved>(&bytes).unwrap(), ruled);
        let lifted = Thieved(Outcome::Purse(
            rareicon_world::thievery::MarkTier::Merchant,
            rareicon_world::thievery::Roll {
                rolled: 15,
                needed: 15,
            },
            rareicon_world::thievery::Lifted::Took,
        ));
        let bytes = postcard::to_allocvec(&lifted).unwrap();
        assert_eq!(postcard::from_bytes::<Thieved>(&bytes).unwrap(), lifted);
    }

    /// An ask to make something crosses as its action's key, and its ruling
    /// as the key or the lack.
    #[test]
    fn a_craft_crosses_as_its_action() {
        use rareicon_world::craft::Lacking;
        let asked = Craft { action: 79 };
        let bytes = postcard::to_allocvec(&asked).unwrap();
        assert_eq!(postcard::from_bytes::<Craft>(&bytes).unwrap(), asked);
        for ruled in [Crafted(Ok(79)), Crafted(Err(Lacking::Level(10)))] {
            let bytes = postcard::to_allocvec(&ruled).unwrap();
            assert_eq!(postcard::from_bytes::<Crafted>(&bytes).unwrap(), ruled);
        }
    }

    /// A bag square crosses as its item's key and a count, with no name in
    /// it, and lands as the same square.
    #[test]
    fn a_bag_crosses_as_keys() {
        use rareicon_world::items::{Item, item};
        use rareicon_world::spells::Spell;
        let bagged = Bagged {
            body: crate::TargetId::Player(1),
            slots: vec![
                Some(Stack::new(Item::Thing(item::DIAMOND), 7)),
                None,
                Some(Stack::new(Item::rune(Spell::Heal), 5)),
            ],
        };
        let bytes = postcard::to_allocvec(&bagged).unwrap();
        assert_eq!(postcard::from_bytes::<Bagged>(&bytes).unwrap(), bagged);

        let square =
            postcard::to_allocvec(&Stack::new(Item::Thing(item::DIAMOND), u16::MAX)).unwrap();
        assert!(square.len() <= 7, "a square took {} bytes", square.len());
        let name = rareicon_world::items::get(item::DIAMOND).r#ref.as_bytes();
        assert!(!square.windows(name.len()).any(|bytes| bytes == name));
    }

    /// A 2D client reaching a 3D server is a refusal at the handshake. That
    /// only works while the two ids differ, and they are written out by hand in
    /// two files.
    #[cfg(feature = "3d")]
    #[test]
    fn the_two_dimensions_do_not_share_an_id() {
        assert_ne!(PROTOCOL_ID, crate::dim3::PROTOCOL_ID);
    }

    /// Two tiles up is in reach through the air and more than a stair's step:
    /// no fight would take that up, so no swing lands it, either way; a step
    /// up is still a fight.
    #[test]
    fn a_swing_is_refused_up_a_rise_no_fight_would_take() {
        use rareicon_world::structures::{FIGHTS_WITHIN_RISE, Level};
        let now = Default::default();
        let at = |x: f32, height: f32| Level {
            at: Vec2::new(x, 0.0),
            storey: Storey::GROUND,
            height,
        };
        let (low, high) = (at(0.0, 0.0), at(8.0, 2.0));
        assert!(!swing_lands(&high, &low, now), "struck down off a ledge");
        assert!(!swing_lands(&low, &high, now), "struck up onto a ledge");
        assert!(swing_lands(&low, &at(8.0, FIGHTS_WITHIN_RISE), now));
    }

    /// Two bodies on the ground within reach and on one footing of height, a
    /// rim between them: everything else in the rule lets the swing land.
    #[test]
    fn a_swing_is_refused_across_a_rim() {
        use rareicon_world::height::{height, walkable};
        use rareicon_world::structures::{Level, apart_on};
        use rareicon_world::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let span = CHUNK_TILES as i32;
        let (here, there) = (0..64)
            .find_map(|n| {
                let chunk = ChunkCoord(IVec2::new(n % 8, n / 8) * 3);
                rareicon_world::work_out_levels(chunk);
                (0..span * span).find_map(|k| {
                    let tile = chunk.origin_tile() + IVec2::new(k % span, k / span);
                    [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y]
                        .into_iter()
                        .flat_map(|way| [way * 2, way * 3])
                        .map(|off| tile + off)
                        .find(|far| {
                            walkable(tile) && walkable(*far) && height(*far) != height(tile)
                        })
                        .map(|far| (centre(tile), centre(far)))
                })
            })
            .expect("no rim near the origin with ground either side of it");
        let now = Default::default();
        let ground = Some(Storey::GROUND);
        let (from, on) = (Level::of(here, ground, now), Level::of(there, ground, now));
        assert!(from.fights(&on));
        assert!(apart_on(here, Storey::GROUND, there, Storey::GROUND, now) <= SWING_REACH);
        assert!(!swing_lands(&from, &on, now), "struck across a rim");
        assert!(!swing_lands(&on, &from, now), "struck back across it");
    }

    #[test]
    fn a_swing_lands_up_and_down_a_stair_flight() {
        use rareicon_world::height::{height, walkable};
        use rareicon_world::structures::Level;
        use rareicon_world::{CHUNK_TILES, ChunkCoord, TILE_SIZE};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * TILE_SIZE as f32;
        let span = CHUNK_TILES as i32;
        let now = Default::default();
        let ground = Some(Storey::GROUND);
        let (top, foot) = (0..64)
            .find_map(|n| {
                let chunk = ChunkCoord(IVec2::new(n % 8 - 4, n / 8 - 4) * 3);
                rareicon_world::work_out_levels(chunk);
                (0..span * span).find_map(|k| {
                    let tile = chunk.origin_tile() + IVec2::new(k % span, k / span);
                    let stair = rareicon_world::stair_at(tile)?;
                    let foot = tile + stair.descent.down() * 2;
                    let (here, there) = (centre(tile), centre(foot));
                    (stair.down == 0
                        && walkable(tile)
                        && walkable(foot)
                        && height(tile) != height(foot)
                        && Level::of(here, ground, now).fights(&Level::of(there, ground, now))
                        && here.distance(there) <= SWING_REACH)
                        .then_some((here, there))
                })
            })
            .expect("no stair flight near the origin");
        let (high, low) = (Level::of(top, ground, now), Level::of(foot, ground, now));
        assert!(!rareicon_world::route::steel_stopped(top, foot));
        assert!(swing_lands(&high, &low, now), "struck down a flight");
        assert!(swing_lands(&low, &high, now), "struck up a flight");
    }

    /// A swing reaches further than an arm and nothing like across a room.
    /// The slack is forgiveness for a predicted body, not a second arm.
    #[test]
    fn a_swing_reaches_an_arm_and_a_tick_of_running() {
        use rareicon_world::structures::Level;
        let at = |x: f32| Level::of(Vec2::new(x, 0.0), None, Default::default());
        assert!(swing_lands(
            &at(0.0),
            &at(SWING_REACH - 1.0),
            Default::default()
        ));
        assert!(!swing_lands(
            &at(0.0),
            &at(SWING_REACH + 1.0),
            Default::default()
        ));
        const { assert!(SWING_REACH < SUMMON_REACH, "a swing outreaches a ritual") };
        assert!(
            SWING_REACH - REACH_SLACK > Deed::Mine.reach(),
            "a body is struck from nearer than a stone"
        );
    }

    /// The cadence is what stops a client that sends a strike every tick from
    /// hitting thirty times a second, so it has to be worth more than a tick.
    /// Sanctuary protects whoever is in it and disarms whoever is in it, so
    /// nobody can stand inside one and swing out of it.
    #[test]
    fn the_spawn_is_somewhere_nobody_can_be_hit() {
        assert!(in_sanctuary(Vec2::ZERO), "a player spawns in the open");
        let (middle, reach) = SANCTUARIES[0];
        assert!(in_sanctuary(middle + Vec2::new(reach - 1.0, 0.0)));
        assert!(!in_sanctuary(middle + Vec2::new(reach + 1.0, 0.0)));
        // Wide enough that somebody at the edge cannot reach somebody who has
        // just loaded in at the middle.
        assert!(reach > SWING_REACH, "a sanctuary a swing reaches across");
    }

    #[test]
    fn a_swing_is_slower_than_a_tick() {
        assert!(BETWEEN_SWINGS > 1.0 / f32::from(crate::TICK_HZ));
        assert!(*SWING_DAMAGE > 0, "a swing that takes nothing off");
    }

    /// Running spends, standing gives back, and the fraction of a unit a
    /// tick costs is not rounded away.
    #[test]
    fn a_run_is_paid_for_and_a_rest_is_repaid() {
        let mut energy = Energy::full(1200);
        let mut breath = Breath::default();
        let step = 1.0 / f32::from(crate::TICK_HZ);
        let mut tick = 1_000;

        for _ in 0..u32::from(crate::TICK_HZ) {
            tick += 1;
            breathe(&mut energy, &mut breath, true, true, tick, step);
        }
        assert_eq!(
            energy.current,
            1200 - SPRINT_COST as u16,
            "a second of running cost the wrong amount"
        );

        // And nothing comes back until the pause is served.
        let flat = energy.current;
        tick += 1;
        breathe(
            &mut energy,
            &mut breath,
            false,
            false,
            tick,
            CATCH_BREATH / 2.0,
        );
        assert_eq!(energy.current, flat, "a rest paid out before the pause");
        for _ in 0..u32::from(crate::TICK_HZ) * 2 {
            tick += 1;
            breathe(&mut energy, &mut breath, false, false, tick, step);
        }
        assert!(energy.current > flat, "standing still gave nothing back");
    }

    /// A companion's run is read off its speed, the one thing both ends have:
    /// past a walk it pays, at a walk or standing it does not.
    #[test]
    fn a_pace_past_a_walk_is_a_run() {
        let step = 1.0 / f32::from(crate::TICK_HZ);
        let second = |velocity: Vec2| {
            let mut energy = Energy::full(1200);
            let mut breath = Breath::default();
            for tick in 1..=u32::from(crate::TICK_HZ) {
                breathe_at(&mut energy, &mut breath, velocity, tick, step);
            }
            energy.current
        };
        assert_eq!(second(Vec2::new(RUN_SPEED, 0.0)), 1200 - SPRINT_COST as u16);
        assert_eq!(
            second(Vec2::new(0.0, STILL_A_WALK)),
            1200,
            "a brisk walk cost breath"
        );
        assert_eq!(second(Vec2::ZERO), 1200);
    }

    /// The jitter this replaced: two ends that started counting at different
    /// moments must still hand out the same point on the same tick, or a
    /// rollback moves the bar.
    #[test]
    fn a_point_falls_on_the_same_tick_wherever_it_is_counted() {
        let step = 1.0 / f32::from(crate::TICK_HZ);
        let refill = |energy: &mut Energy, breath: &mut Breath, ticks: std::ops::Range<u32>| {
            ticks
                .map(|tick| {
                    breathe(energy, breath, false, false, tick, step);
                    (tick, energy.current)
                })
                .collect::<Vec<_>>()
        };
        let low = Energy {
            current: 10,
            max: 1200,
        };
        let rested = Breath {
            rested: CATCH_BREATH,
        };

        // The server's pool, counted from here.
        let (mut energy, mut breath) = (low, rested);
        let server = refill(&mut energy, &mut breath, 5_000..5_090);

        // The client's, which had been counting for a while before a rollback
        // put it back on the server's number.
        let (mut energy, mut breath) = (low, rested);
        refill(&mut energy, &mut breath, 4_987..5_000);
        energy.current = low.current;
        let client = refill(&mut energy, &mut breath, 5_000..5_090);

        assert_eq!(
            server, client,
            "a replay handed out a point on another tick"
        );

        // And what a stretch of ticks comes to does not depend on where the
        // counting began.
        let gained = |from: u32| {
            (from..from + 30)
                .map(|tick| u32::from(whole_on(7.2, tick)))
                .sum::<u32>()
        };
        for from in [1, 17, 4_000_000_000] {
            assert!(
                (7..=8).contains(&gained(from)),
                "{} from {from}",
                gained(from)
            );
        }
    }

    /// An empty bar walks. The floor is what stops the gait flickering as the
    /// first point back is spent on the tick it arrives.
    #[test]
    fn an_empty_bar_walks() {
        assert!(breathing(Some(&Energy::full(1200))));
        assert!(!breathing(Some(&Energy {
            current: 0,
            max: 1200
        })));
        assert!(!breathing(Some(&Energy {
            current: SPRINT_FLOOR - 1,
            max: 1200,
        })));
        assert!(breathing(Some(&Energy {
            current: SPRINT_FLOOR,
            max: 1200,
        })));
        // A body with no pool at all is not held to a rule it cannot keep.
        assert!(breathing(None));
    }

    /// Refused outright rather than half-paid, and free to a body with no
    /// pool to be short of.
    #[test]
    fn a_blow_is_paid_in_full_or_not_at_all() {
        let mut pool = Energy::full(1200);
        assert!(pay(Some(&mut pool), AXE_COST));
        assert_eq!(pool.current, 1200 - AXE_COST);

        pool.current = AXE_COST - 1;
        assert!(!pay(Some(&mut pool), AXE_COST));
        assert_eq!(pool.current, AXE_COST - 1, "a refused blow was charged");

        assert!(pay(None, AXE_COST));
        assert_eq!(blow_cost(Deed::Chop), Some(AXE_COST));
        assert_eq!(blow_cost(Deed::Mine), None);
    }

    fn swinger(app: &mut App, energy: u16) -> Entity {
        app.world_mut()
            .spawn((
                ActionState(PlayerInput::Move(MoveIntent {
                    strike: Some(Strike {
                        slot: 0,
                        target: None,
                        armed: true,
                        toward: [0, 0],
                    }),
                    ..default()
                })),
                Health::full(20),
                Energy {
                    current: energy,
                    max: 1200,
                },
                Cadence::default(),
            ))
            .id()
    }

    fn swing_tick(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    #[test]
    fn a_swing_holds_the_feet_for_its_clip_and_lets_them_go() {
        let mut app = App::new();
        // Bare, so the tick is only what this test puts on the clock.
        app.init_resource::<Time<Fixed>>();
        app.add_systems(Update, (walk::<(), ()>, swing::<()>).chain());
        let who = swinger(&mut app, 1200);
        app.world_mut()
            .entity_mut(who)
            .insert((Position(Vec2::ZERO), Velocity(Vec2::ZERO)));
        let east = |strike| {
            PlayerInput::Move(MoveIntent {
                right: true,
                strike,
                ..default()
            })
        };
        let tick = 1.0 / f32::from(crate::TICK_HZ);
        let at = |app: &App| app.world().get::<Position>(who).unwrap().0;

        app.world_mut()
            .get_mut::<ActionState<PlayerInput>>(who)
            .unwrap()
            .0 = east(Some(Strike {
            slot: SLASH_SLOT,
            target: None,
            armed: true,
            toward: [0, 0],
        }));
        swing_tick(&mut app, tick);
        app.world_mut()
            .get_mut::<ActionState<PlayerInput>>(who)
            .unwrap()
            .0 = east(None);

        let struck = at(&app);
        for _ in 1..Planted::swing(0).ticks {
            swing_tick(&mut app, tick);
            assert_eq!(at(&app), struck, "walked on through the swing");
        }
        swing_tick(&mut app, tick);
        swing_tick(&mut app, tick);
        assert!(at(&app).x > struck.x, "still held after the swing");
    }

    /// Offline a rage blow is paid for in rage alone, so online it must not
    /// also cost breath.
    #[test]
    fn a_rage_blow_costs_no_breath() {
        let strike = |slot| Strike {
            slot,
            target: None,
            armed: true,
            toward: [0, 0],
        };
        assert_eq!(strike_cost(strike(SLASH_SLOT)), SWING_COST);
        assert_eq!(strike_cost(strike(RAGE_SLOT)), 0);
    }

    #[test]
    fn a_rage_blow_is_thrown_only_with_the_rage_to_pay_for_it() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, swing::<()>);
        let who = swinger(&mut app, 1200);
        app.world_mut()
            .get_mut::<ActionState<PlayerInput>>(who)
            .unwrap()
            .0 = PlayerInput::Move(MoveIntent {
            strike: Some(Strike {
                slot: RAGE_SLOT,
                target: None,
                armed: true,
                toward: [0, 0],
            }),
            ..default()
        });
        let tick = 1.0 / f32::from(crate::TICK_HZ);

        swing_tick(&mut app, tick);
        assert!(
            !app.world().get::<Cadence>(who).unwrap().thrown(),
            "thrown with no rage"
        );

        let cost = rareicon_world::sheet::RAGE_COST as u16;
        app.world_mut().entity_mut(who).insert(crate::Rage {
            current: cost,
            max: cost * 4,
        });
        swing_tick(&mut app, tick);
        assert!(app.world().get::<Cadence>(who).unwrap().thrown());
        assert_eq!(app.world().get::<crate::Rage>(who).unwrap().current, 0);
    }

    /// A key held every tick is charged once per swing, not once per tick.
    #[test]
    fn a_held_strike_is_paid_for_once_a_swing() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, swing::<()>);
        let who = swinger(&mut app, 1200);
        let tick = 1.0 / f32::from(crate::TICK_HZ);

        swing_tick(&mut app, tick);
        assert!(app.world().get::<Cadence>(who).unwrap().thrown());
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            1200 - SWING_COST
        );

        for _ in 0..3 {
            swing_tick(&mut app, tick);
            assert!(!app.world().get::<Cadence>(who).unwrap().thrown());
        }
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            1200 - SWING_COST,
            "a held key was billed every tick"
        );

        swing_tick(&mut app, BETWEEN_SWINGS);
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            1200 - SWING_COST * 2
        );
    }

    /// Short of the cost is no swing at all rather than the last of the pool.
    #[test]
    fn a_swing_short_of_the_cost_is_refused_and_not_billed() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, swing::<()>);
        let who = swinger(&mut app, SWING_COST - 1);

        swing_tick(&mut app, BETWEEN_SWINGS);
        assert!(!app.world().get::<Cadence>(who).unwrap().thrown());
        assert_eq!(
            app.world().get::<Energy>(who).unwrap().current,
            SWING_COST - 1
        );

        app.world_mut().get_mut::<Energy>(who).unwrap().current = SWING_COST;
        swing_tick(&mut app, BETWEEN_SWINGS);
        assert!(app.world().get::<Cadence>(who).unwrap().thrown());
        assert_eq!(app.world().get::<Energy>(who).unwrap().current, 0);
    }

    fn strike_on(app: &mut App, who: Entity, asked: bool) {
        let intent = MoveIntent {
            strike: asked.then_some(Strike {
                slot: 0,
                target: None,
                armed: true,
                toward: [0, 0],
            }),
            ..default()
        };
        *app.world_mut()
            .get_mut::<ActionState<PlayerInput>>(who)
            .unwrap() = ActionState(PlayerInput::Move(intent));
    }

    fn play(app: &mut App, who: Entity, asks: &[bool]) -> Vec<(u16, Cadence)> {
        let tick = 1.0 / f32::from(crate::TICK_HZ);
        asks.iter()
            .map(|&asked| {
                strike_on(app, who, asked);
                swing_tick(app, tick);
                let world = app.world();
                (
                    world.get::<Energy>(who).unwrap().current,
                    *world.get::<Cadence>(who).unwrap(),
                )
            })
            .collect()
    }

    /// What a rollback does to a swing: rewind to a tick, replay the same
    /// inputs. The replay has to land where the first run did, which it only
    /// does from the rewound cadence -- hence `local_rollback::<Cadence>`.
    #[test]
    fn a_replayed_swing_is_the_swing_that_was_played() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, swing::<()>);
        let who = swinger(&mut app, 1200);
        // A swing, a press inside its cooldown, and one after it.
        let asks: Vec<bool> = (0..17).map(|tick| [0, 3, 15].contains(&tick)).collect();
        let rewound = (
            *app.world().get::<Energy>(who).unwrap(),
            *app.world().get::<Cadence>(who).unwrap(),
        );

        let first = play(&mut app, who, &asks);
        let unrewound = play(&mut app, who, &asks[..1]);

        app.world_mut().entity_mut(who).insert(rewound);
        let replayed = play(&mut app, who, &asks);

        assert_eq!(first, replayed, "a replay billed or paced differently");
        assert!(first[0].1.thrown(), "the first press did not swing");
        assert!(!first[3].1.thrown(), "a press inside the cooldown swung");
        assert!(
            first[15].1.thrown(),
            "the press after the cooldown did not swing"
        );
        assert!(
            !unrewound[0].1.thrown(),
            "replaying against a live cadence swung, so this proves nothing"
        );
    }

    #[test]
    fn a_nudge_is_not_a_rollback_and_a_step_is() {
        let at = Position(Vec2::new(10.0, 10.0));
        assert!(!position_differs(&at, &Position(at.0 + Vec2::splat(0.1))));
        assert!(position_differs(&at, &Position(at.0 + Vec2::new(1.0, 0.0))));
    }

    /// A small error is given up over frames; a teleport's is dropped at once.
    #[test]
    fn a_correction_blends_and_a_teleport_snaps() {
        let none = Position::base_value();
        let small = Position(Vec2::new(8.0, 0.0));
        assert_eq!(
            decay_position_error(none, small, 0.5).0,
            Vec2::new(4.0, 0.0)
        );
        let far = Position(Vec2::new(SNAP_DISTANCE + 1.0, 0.0));
        assert_eq!(decay_position_error(none, far, 0.9), none);
        assert_eq!(none.diff(&small), small);
    }

    /// A pool cannot be overfilled or spent past nothing, which is what keeps
    /// the two ends' arithmetic from disagreeing at the edges.
    #[test]
    fn a_pool_stops_at_both_ends() {
        let mut energy = Energy::full(30);
        energy.spend(99);
        assert_eq!(energy.current, 0);
        energy.restore(99);
        assert_eq!(energy.current, 30);
    }

    /// The line the server places a companion in is the line the offline game
    /// draws, or a party looks different depending on who is watching.
    #[test]
    fn the_line_is_fanned_out_behind_the_leader() {
        assert_eq!(
            station(Vec2::ZERO, 0),
            Vec2::ZERO,
            "slot nought is the leader"
        );
        for slot in 1..FORMATION.len() as u8 {
            let place = station(Vec2::ZERO, slot);
            assert!(place.y < 0.0, "slot {slot} stands in front of the leader");
            assert!(place != Vec2::ZERO, "slot {slot} stands on the leader");
        }
        // Past the end everybody shares the last place rather than panicking.
        let last = station(Vec2::ZERO, FORMATION.len() as u8 - 1);
        assert_eq!(station(Vec2::ZERO, 200), last);
    }

    /// The hysteresis, which is what stops a companion shuffling on the spot.
    #[test]
    fn a_companion_settles_nearer_than_it_sets_off() {
        const { assert!(HOLDS_STATION < LEAVES_STATION) };
    }

    #[test]
    fn opposed_keys_are_no_movement() {
        let intent = MoveIntent {
            left: true,
            right: true,
            ..default()
        };

        assert_eq!(intent.to_world_dir(), Vec2::ZERO);
    }

    /// Half a second of walking east is half a second's worth of pixels, not a
    /// tick's worth and not a frame's. The step is what makes the server's
    /// answer match the client's prediction.
    #[test]
    fn a_world_walks_at_its_own_pace() {
        let walked = |pace: Option<Pace>| {
            let mut app = App::new();
            app.init_resource::<Time<Fixed>>();
            if let Some(pace) = pace {
                app.insert_resource(pace);
            }
            app.add_systems(Update, walk::<(), ()>);
            let who = swinger(&mut app, 1200);
            app.world_mut().entity_mut(who).insert((
                Position(Vec2::ZERO),
                Velocity(Vec2::ZERO),
                ActionState(PlayerInput::Move(MoveIntent {
                    right: true,
                    ..default()
                })),
            ));
            swing_tick(&mut app, 1.0 / f32::from(crate::TICK_HZ));
            app.world().get::<Velocity>(who).unwrap().0.length()
        };
        let own = walked(Some(Pace {
            walk: WALK_SPEED * 2.0,
            run: RUN_SPEED * 2.0,
        }));
        let default = walked(None);
        assert!(default > 0.0);
        assert!(
            (own / default - 2.0).abs() < 1e-3,
            "{own} against {default}"
        );
    }

    #[test]
    fn a_walk_covers_speed_times_time() {
        let intent = MoveIntent {
            right: true,
            ..default()
        };

        let travelled = intent.to_world_dir() * WALK_SPEED * 0.5;

        assert_eq!(travelled, Vec2::new(WALK_SPEED * 0.5, 0.0));
    }

    /// A body in a cart sits where the cart has it, whatever its keys say,
    /// on whichever end walks it.
    #[test]
    fn a_rider_sits_in_its_cart_and_does_not_walk() {
        use rareicon_world::transport::cart::{self, CartId, CartPose, Riding};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_systems(Update, walk::<(), ()>);
        let Some(wagon) = cart::laid()
            .iter()
            .position(|laid| laid.kind == cart::Kind::Wagon)
        else {
            return;
        };
        let id = CartId(wagon as u16);
        let pose = CartPose {
            at: cart::laid()[wagon].at + Vec2::new(30.0, 10.0),
            ..cart::laid()[wagon].pose(id)
        };
        app.world_mut().spawn(pose);
        let riding = Riding { cart: id, seat: 1 };
        let rider = app
            .world_mut()
            .spawn((
                ActionState(PlayerInput::Move(MoveIntent {
                    right: true,
                    ..default()
                })),
                Health::full(20),
                Position(Vec2::ZERO),
                Velocity(Vec2::ZERO),
                riding,
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.5));
        app.update();
        assert_eq!(
            app.world().get::<Position>(rider).unwrap().0,
            cart::seat(pose, 1)
        );
        assert_eq!(app.world().get::<Velocity>(rider).unwrap().0, Vec2::ZERO);
    }

    /// A living body walks in the same run, so the test cannot pass by the
    /// system never having run.
    #[test]
    fn a_corpse_does_not_walk_and_a_living_body_does() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        // `Update` rather than `FixedUpdate`: the fixed schedule runs only once
        // enough virtual time has accumulated, and a test that asserts about a
        // system which never ran asserts nothing.
        app.add_systems(Update, walk::<(), ()>);

        let east = ActionState(PlayerInput::Move(MoveIntent {
            right: true,
            ..default()
        }));

        let dead = app
            .world_mut()
            .spawn((
                east.clone(),
                Health {
                    current: 0,
                    max: 20,
                },
                Position(Vec2::ZERO),
                Velocity(Vec2::new(WALK_SPEED, 0.0)),
            ))
            .id();
        let alive = app
            .world_mut()
            .spawn((
                east,
                Health::full(20),
                Position(Vec2::ZERO),
                Velocity(Vec2::ZERO),
            ))
            .id();

        // `Time<Fixed>`'s delta is zero until the fixed schedule has actually
        // run, so a tick's worth is put on the clock by hand. Without this the
        // step is nought and nothing moves, corpse or not.
        app.world_mut()
            .resource_mut::<Time<Fixed>>()
            .advance_by(std::time::Duration::from_secs_f32(0.5));
        app.update();

        assert!(
            app.world().get::<Position>(alive).unwrap().0.x > 0.0,
            "the living body did not walk, so this test proves nothing"
        );
        assert_eq!(
            app.world().get::<Position>(dead).unwrap().0,
            Vec2::ZERO,
            "a corpse walked"
        );
        assert_eq!(
            app.world().get::<Velocity>(dead).unwrap().0,
            Vec2::ZERO,
            "a corpse kept the velocity that picks its animation"
        );
    }

    /// In the rain a body on damp ground walks at the rain's share of its
    /// pace, under the sky the server holds; on a clear day at the whole of it.
    #[test]
    fn the_walk_goes_slower_on_mud_in_the_rain() {
        use rareicon_world::weather::{Sky as Held, Weather};
        let centre = |tile: IVec2| (tile.as_vec2() + 0.5) * rareicon_world::TILE_SIZE as f32;
        let mud = (0..400)
            .flat_map(|ring: i32| {
                (-ring..=ring).flat_map(move |y| {
                    (-ring..=ring)
                        .filter(move |x| x.abs() == ring || y.abs() == ring)
                        .map(move |x| IVec2::new(x, y) * 3)
                })
            })
            .find(|tile| {
                rareicon_world::height::walkable(*tile)
                    && rareicon_world::wade::muddy(*tile)
                    && rareicon_world::wade::depth(*tile) == 0.0
                    && !rareicon_world::bridge::on_deck(centre(*tile))
            })
            .expect("damp ground near the origin");
        let pace = |sky: Held| {
            let mut app = App::new();
            app.add_plugins(MinimalPlugins)
                .insert_resource(Sky(sky))
                .add_systems(Update, walk::<(), ()>);
            let body = app
                .world_mut()
                .spawn((
                    ActionState(PlayerInput::Move(MoveIntent {
                        right: true,
                        ..default()
                    })),
                    Position(centre(mud)),
                    Velocity(Vec2::ZERO),
                ))
                .id();
            app.world_mut()
                .resource_mut::<Time<Fixed>>()
                .advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.update();
            app.world().get::<Velocity>(body).unwrap().0.x
        };
        let rain = rareicon_world::rule::Rule::Rain.share().less;
        // Within a float of it: the velocity is the step taken over the tick.
        assert!((pace(Held::Held(Weather::Clear)) - WALK_SPEED).abs() < 1e-3);
        assert!((pace(Held::Held(Weather::Rain)) - WALK_SPEED * rain).abs() < 1e-3);
    }

    /// Halfway between two sent positions is the middle of them. The ends
    /// matter more than the middle: `t = 0` landing anywhere but the earlier
    /// sample is a body that jumps every time a packet arrives.
    #[test]
    fn interpolation_holds_both_ends() {
        let from = Position(Vec2::new(10.0, 0.0));
        let to = Position(Vec2::new(20.0, 0.0));

        assert_eq!(lerp_position(from, to, 0.0), from);
        assert_eq!(lerp_position(from, to, 1.0), to);
        assert_eq!(lerp_position(from, to, 0.5), Position(Vec2::new(15.0, 0.0)));
    }

    /// A diagonal is a unit vector, not `(1, 1)`. Without this a player
    /// walking north-east covers ground 41% faster than one walking north, and
    /// the server and client disagree about where they got to.
    #[test]
    fn a_diagonal_is_not_faster_than_a_cardinal() {
        let diagonal = MoveIntent {
            up: true,
            right: true,
            ..default()
        };

        assert!((diagonal.to_world_dir().length() - 1.0).abs() < 1e-5);
    }

    /// The server walks the keys the way the client's screen shows them, or a
    /// player looking at the diamond is walked a quarter turn off.
    #[test]
    fn up_in_the_diamond_walks_north_west() {
        let up = MoveIntent {
            up: true,
            view: View::Diamond,
            ..default()
        };

        assert!(
            up.to_world_dir()
                .abs_diff_eq(Vec2::new(-1.0, 1.0).normalize(), 1e-6)
        );
    }
}
