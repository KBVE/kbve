//! The characters that are played, held in memory and written behind to the disk.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use kbve_proto::kbve::chuckrpg::v1::{
    ZoneDeed, ZoneDeedKind, ZoneLying, ZoneOwn, ZonePlace, ZoneSourceKind, ZoneTable,
    ZoneTableStands, ZoneVitals, zone_place, zone_server_message, zone_shelf,
};
use psx_sim::PlayerId;
use tokio::sync::{Notify, mpsc};
use tokio::time::sleep;

use crate::altar;
use crate::guard::Guard;
use crate::heaps::{Ground, Heaps, Key, Loose, Reach, Shift, Trail, Which};
use crate::hub::{framed, is_ref};
use crate::saves::{Kept, Said, Saves, Told, Write, Wrote, drawn, now_ms};
use crate::sheet::{Filling, OVER_MADE, Place, Sheet, Untraded, Weighed};
use crate::sources::{Own, REASONS, Shared, Shelves, Springs, Take, When, reason};
use crate::things::{Shelved, Stands, Things};

/// How often what has changed is written; with the time that takes, it is to be under 5 s.
const WRITES: Duration = Duration::from_secs(3);
/// How long it waits for more that a player is to hear is on the disk.
const SOON: Duration = Duration::from_millis(100);
/// And for more that others are to see lie on the ground.
const SEEN: Duration = Duration::from_millis(500);
/// How long a page has to begin with what is owed of those before it, until the bags are filled.
const BEGINS: Duration = Duration::from_secs(5);
/// How long a character stays after its player leaves.
const STAYS: Duration = Duration::from_secs(60);
/// How long to wait to write again what could not be, when the zone stops.
const AGAIN: Duration = Duration::from_millis(200);
/// Ticks for which answers to deeds are gathered.
const ANSWERS: u32 = 5;
/// Answers one player may be behind by, past which their socket is closed.
pub const OWNS: usize = 256;
/// Refusals told of in the log in each `QUIET`.
const LINES: u32 = 10;
const QUIET: Duration = Duration::from_secs(10);
const REFS: usize = 8;
/// How often what another zone was first to have is weighed again in one go.
const TRIES: u32 = 4;
/// How many deeds are kept to be weighed again, past which none is taken: at a page's own rate, a quarter of an hour of them.
const WAITING: usize = 4096;

/// How long one is new for whom others are to find what they lay down.
const YOUNG_MS: i64 = 24 * 60 * 60 * 1000;

/// No way a file ever is.
const UNREAD: i64 = -1;

pub(crate) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What was done to a character, to be done again if what came before it does not stand.
enum Done {
    /// One that was let through.
    Deed {
        page: u32,
        deed: Box<ZoneDeed>,
        when: When,
        /// What the heap it laid is called.
        heap: Option<u64>,
    },
    /// One that was refused, and what was paid for it given back: its page has been told, so it is never let through.
    Unpaid(Box<ZoneDeed>),
    /// The bags were filled.
    Fill,
    /// Things changed hands with another player. It is done again never: where this falls, so does the other's.
    Swap,
}

/// What a deed is weighed against, but for the character.
struct World<'a> {
    shared: &'a mut Shared,
    things: &'a mut Things,
    heaps: &'a mut Heaps,
    who: &'a str,
    whose: &'a Key,
}

/// From where, and as what, a character does a deed.
#[derive(Clone, Copy)]
enum Stood {
    At(Stands, PlayerId),
    /// It was weighed before; a heap that it laid keeps its name.
    Before(Option<u64>),
}

/// A player as the zone has them at a tick.
#[derive(Clone, Debug, Default)]
pub struct Afoot {
    pub player: PlayerId,
    /// Where they stand in the valley or below it.
    pub place: Option<Place>,
    /// And those who go with them.
    pub allies: Vec<[f32; 3]>,
    pub hours: f64,
    /// Whether they are dead, and whether they struck or were hurt just now.
    pub down: bool,
    pub fights: bool,
}

/// How a character was before the first deed that took from a shared source and is not on the disk yet, and all since.
struct Undo {
    sheet: Sheet,
    own: Own,
    /// How many of `State.takes` were from before.
    held: usize,
    deeds: Vec<Done>,
}

struct State {
    sheet: Sheet,
    own: Own,
    made_ms: i64,
    /// What it had from sources since it was last written.
    takes: Vec<Take>,
    /// What it did to the houses since then, of which its player is not told before that is written.
    shelved: Vec<Shelved>,
    /// And to the ground.
    shifts: Vec<Shift>,
    trail: Trail,
    /// The last deed that is in its save.
    told: Option<Told>,
    /// And which trades are settled in it.
    settled: Vec<u32>,
    undo: Option<Undo>,
    /// Whom it traded with, until that is on the disk or undone: neither is written without the other.
    bond: Option<Arc<Character>>,
    /// Whether the last trade stood, until its player is told.
    traded: Option<bool>,
    /// What its save says of the bags, if its sheet had none.
    filling: Option<Filling>,
    /// Rises when its sheet is replaced, so that a write that was begun before does not count towards what is held here.
    sheets: u64,
    /// Deeds that were let through and then did not stand, by their pages, which are still to be told, and what each was to take from the ground.
    fell: Vec<(u32, u32, Option<Which>)>,
    /// Rises with each change, so that a write knows whether it had the last.
    version: u64,
    /// Since when something has not been written.
    changed: Option<Instant>,
    changed_ms: i64,
    kept: Vec<(u32, u32)>,
    kept_ms: i64,
    /// Whether its slot has no save.
    unborn: bool,
    /// Whether it is another's to write, or erased.
    lost: bool,
    /// Whether the player is to be told all of it.
    anew: bool,
    sockets: usize,
    left: Option<Instant>,
}

impl State {
    fn touch(&mut self) {
        self.version += 1;
        self.changed_ms = now_ms();
        self.changed.get_or_insert_with(Instant::now);
    }

    /// Fills the bags, unless they are. Returns whether it did.
    fn fills(&mut self) -> bool {
        let Some(filling) = self.filling.as_ref().filter(|_| self.sheet.bags.is_none()) else {
            return false;
        };
        self.sheet.fill(filling);
        if let Some(undo) = &mut self.undo {
            undo.deeds.push(Done::Fill);
        }
        self.touch();
        true
    }

    /// Whether what they have may be what every new character has, or a guest said they had.
    fn young(&self, ms: i64) -> bool {
        let made = self.made_ms.saturating_abs();
        self.unborn || (made > 0 && ms.saturating_sub(made) < YOUNG_MS)
    }

    fn weighs(
        &mut self,
        page: u32,
        deed: &ZoneDeed,
        (when, stood): (When, Stood),
        world: &mut World,
    ) -> Weighed {
        if self.undo.as_ref().is_some_and(|u| u.deeds.len() >= WAITING)
            && deed.seq > self.sheet.ack(page)
        {
            self.sheet.passes(page, deed.seq);
            return Weighed::Refused("too much waits to be written");
        }
        let held = self.takes.len();
        let before = (self.undo.is_none() && takes_shared(deed)).then(|| Undo {
            sheet: self.sheet.clone(),
            own: self.own.clone(),
            held,
            deeds: Vec::new(),
        });
        let (stands, player, reach, id) = match stood {
            Stood::At(stands, player) => (stands, player, Reach::By(&self.trail), None),
            Stood::Before(heap) => (Stands::Been, 0, Reach::Been, heap),
        };
        let young = self.young(when.ms);
        let mut springs = Springs {
            own: &mut self.own,
            shared: world.shared,
            takes: &mut self.takes,
            shelves: Shelves {
                things: world.things,
                who: world.who,
                stands,
                shelved: &mut self.shelved,
            },
            ground: Ground {
                heaps: world.heaps,
                whose: world.whose,
                young,
                player,
                reach,
                shifts: &mut self.shifts,
                id,
            },
            made_ms: self.made_ms,
            when,
        };
        let weighed = self.sheet.deed(page, deed, &mut springs);
        let heap = springs.ground.id;
        if weighed == Weighed::Done {
            if let Some(told) = self.told {
                self.sheet.saved(told);
            }
            self.undo = self.undo.take().or(before);
            if let Some(undo) = &mut self.undo {
                let deed = Box::new(deed.clone());
                undo.deeds.push(Done::Deed {
                    page,
                    deed,
                    when,
                    heap,
                });
            }
        } else if weighed == Weighed::Refused(OVER_MADE)
            && let Some(undo) = &mut self.undo
        {
            undo.deeds.push(Done::Unpaid(Box::new(deed.clone())));
        }
        weighed
    }

    /// Has the sheet be as it is after a trade with that one, until that is on the disk.
    fn swaps(&mut self, after: Sheet, with: &Arc<Character>) {
        let held = self.takes.len();
        let sheet = std::mem::replace(&mut self.sheet, after);
        let undo = self.undo.get_or_insert_with(|| Undo {
            sheet,
            own: self.own.clone(),
            held,
            deeds: Vec::new(),
        });
        undo.deeds.push(Done::Swap);
        self.bond = Some(with.clone());
        self.touch();
    }

    /// Whether it is still as the trade it is in left it.
    fn swapped(&self) -> bool {
        let mut done = self.undo.iter().flat_map(|u| &u.deeds);
        !self.lost && done.any(|d| matches!(d, Done::Swap))
    }

    /// Has what was taken from shared sources and is not on the disk be there again.
    fn gives_back(&mut self, world: &mut World) {
        world.shared.back(&self.takes);
        world.things.drops(world.who);
        world.heaps.back(&self.shifts);
        self.takes.clear();
        self.shelved.clear();
        self.shifts.clear();
        self.undo = None;
    }

    /// It is on the disk as it was with so many deeds that may not have stood.
    fn settles(&mut self, write: Write, deeds: usize, own: Option<Own>) {
        self.takes.drain(..write.takes.len());
        self.shelved.drain(..write.shelved.len());
        self.shifts.drain(..write.shifts.len());
        let Some(undo) = &mut self.undo else {
            return;
        };
        match own {
            // Begun while it was written.
            None => undo.held -= write.takes.len(),
            Some(_) if undo.deeds.len() == deeds => self.undo = None,
            Some(own) => {
                undo.deeds.drain(..deeds);
                (undo.sheet, undo.own, undo.held) = (write.sheet, own, 0);
            }
        }
    }

    /// Weighs all again since the first deed that may not stand, as `world` is now put right.
    fn again(&mut self, world: &mut World) {
        let Some(undo) = self.undo.take() else {
            return;
        };
        world.shared.back(&self.takes[undo.held..]);
        self.takes.truncate(undo.held);
        // None is from before, as the first of them begins it.
        world.things.drops(world.who);
        world.heaps.back(&self.shifts);
        self.shelved.clear();
        self.shifts.clear();
        let now = (self.sheet.vitals, self.sheet.place);
        let sheet = std::mem::replace(&mut self.sheet, undo.sheet);
        self.own = undo.own;
        self.sheet.denied = sheet.denied;
        for done in undo.deeds {
            match done {
                Done::Deed {
                    page,
                    deed,
                    when,
                    heap,
                } => {
                    let at = (when, Stood::Before(heap));
                    if self.weighs(page, &deed, at, world) != Weighed::Done {
                        if altar::asked(&deed) {
                            self.sheet.denies(page, deed.seq);
                        }
                        self.fell.push((page, deed.seq, lifted(&deed, page)));
                    }
                }
                Done::Unpaid(deed) => {
                    self.sheet.unpays(&deed);
                    if let Some(undo) = &mut self.undo {
                        undo.deeds.push(Done::Unpaid(deed));
                    }
                }
                Done::Fill => _ = self.fills(),
                Done::Swap => {}
            }
        }
        (self.sheet.vitals, self.sheet.place) = now;
        self.sheet.pages = sheet.pages;
        self.sheet.settles(&self.settled);
        self.touch();
    }
}

fn takes_shared(deed: &ZoneDeed) -> bool {
    let places = [&deed.from, &deed.to].into_iter().flatten();
    places.filter_map(|p| p.place.as_ref()).any(|p| match p {
        zone_place::Place::Source(s) => {
            matches!(s.kind(), ZoneSourceKind::Prop | ZoneSourceKind::Foe)
        }
        zone_place::Place::Shelf(_) | zone_place::Place::Lying(_) => true,
        _ => false,
    })
}

/// Whether a deed lays a heap or takes from one.
fn grounds(deed: &ZoneDeed) -> bool {
    deed.heap.is_some() || lifted(deed, 0).is_some()
}

/// The heap a deed takes from.
fn lifted(deed: &ZoneDeed, page: u32) -> Option<Which> {
    match deed.from.as_ref()?.place.as_ref()? {
        zone_place::Place::Lying(lying) => Some(Which::of(lying, page)),
        _ => None,
    }
}

pub struct Character {
    key: Key,
    hold: String,
    /// Locked before any `state`, by whoever locks two of those or means to write them.
    swaps: Arc<Mutex<()>>,
    /// Of two, that of the lesser key is locked first.
    state: Mutex<State>,
    /// Locked after `state`, where both are.
    shared: Arc<Mutex<Shared>>,
    /// And that after both.
    things: Arc<Mutex<Things>>,
    /// And that after all three.
    heaps: Arc<Mutex<Heaps>>,
    wake: Arc<Notify>,
    lays: Arc<Notify>,
}

impl Character {
    fn world<T>(&self, does: impl FnOnce(&mut World) -> T) -> T {
        does(&mut World {
            shared: &mut locked(&self.shared),
            things: &mut locked(&self.things),
            heaps: &mut locked(&self.heaps),
            who: &self.hold,
            whose: &self.key,
        })
    }

    /// It is another's from here on, or nobody's.
    fn loses(&self) {
        let mut state = locked(&self.state);
        state.lost = true;
        self.world(|world| state.gives_back(world));
    }
}

/// Locks two characters, for whoever holds their `swaps`.
fn both<'a>(one: &'a Character, other: &'a Character) -> [MutexGuard<'a, State>; 2] {
    if one.key <= other.key {
        let first = locked(&one.state);
        [first, locked(&other.state)]
    } else {
        let first = locked(&other.state);
        [locked(&one.state), first]
    }
}

/// Undoes the trade that one is in, for both. The pen is held, and so is `swaps`. Returns how many deeds fell with it.
fn parts(one: &Arc<Character>, _swaps: &MutexGuard<'_, ()>) -> usize {
    let Some(other) = locked(&one.state).bond.clone() else {
        return 0;
    };
    let mut fell = 0;
    for (character, mut state) in [one, &other].into_iter().zip(both(one, &other)) {
        if state.swapped() {
            let before = state.fell.len();
            character.world(|world| state.again(world));
            fell += state.fell.len() - before;
        }
        (state.bond, state.traded) = (None, Some(false));
    }
    tracing::info!("a trade did not stand, and {fell} deeds with it");
    fell
}

/// How a character was as a write of it began.
struct Begun {
    character: Arc<Character>,
    version: u64,
    sheets: u64,
    deeds: usize,
    own: Option<Own>,
}

impl Begun {
    fn of(character: &Arc<Character>, state: &State) -> (Write, Self) {
        let write = Write {
            account: character.key.0.clone(),
            slot: character.key.1,
            hold: character.hold.clone(),
            sheet: state.sheet.clone(),
            takes: state.takes.clone(),
            shelved: state.shelved.clone(),
            shifts: state.shifts.clone(),
        };
        let deeds = state.undo.as_ref().map_or(0, |u| u.deeds.len());
        let begun = Self {
            character: character.clone(),
            version: state.version,
            sheets: state.sheets,
            deeds,
            own: (deeds > 0).then(|| state.own.clone()),
        };
        (write, begun)
    }
}

/// A character for as long as a socket plays it.
pub struct Held(Arc<Character>);

impl Held {
    pub fn whose(&self) -> &Key {
        &self.0.key
    }

    fn of(character: Arc<Character>) -> Self {
        locked(&character.state).sockets += 1;
        Self(character)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut state = locked(&self.0.state);
        state.sockets -= 1;
        state.left = Some(Instant::now());
        drop(state);
        self.0.wake.notify_one();
    }
}

pub struct Live {
    pub saves: Saves,
    zone: String,
    loads: AtomicU64,
    /// Held while a character is loaded, so that none is twice.
    door: tokio::sync::Mutex<()>,
    /// Held through a write, so that an older one never ends after a newer.
    pen: tokio::sync::Mutex<()>,
    /// Shared by saves that are being put, so that who lists them has each that was let through.
    pub puts: tokio::sync::RwLock<()>,
    /// As `Character.swaps`.
    swaps: Arc<Mutex<()>>,
    stopping: AtomicBool,
    all: Mutex<HashMap<Key, Arc<Character>>>,
    /// What is gone from the sources that are the same for all.
    pub shared: Arc<Mutex<Shared>>,
    pub things: Arc<Mutex<Things>>,
    pub heaps: Arc<Mutex<Heaps>>,
    /// How the file was when all that lies on the ground was last read from it.
    read: AtomicI64,
    wake: Arc<Notify>,
    lays: Arc<Notify>,
    pub written: AtomicU64,
    /// Deeds that did not stand after all, as another zone was first.
    pub fell: AtomicU64,
}

impl Live {
    pub fn new(saves: Saves) -> Arc<Self> {
        // Without it the file still has the last word on each.
        let shared = saves.shared().unwrap_or_else(|e| {
            tracing::error!("what is gone from the sources could not be read: {e:#}");
            Vec::new()
        });
        let shelves = saves.shelves().unwrap_or_else(|e| {
            tracing::error!("what was taken from the houses could not be read: {e:#}");
            Vec::new()
        });
        let (read, heaps) = match saves.heaps(None) {
            Ok(all) => all.unwrap_or_default(),
            Err(e) => {
                tracing::error!("what lies on the ground could not be read: {e:#}");
                (UNREAD, Vec::new())
            }
        };
        Arc::new(Self {
            heaps: Arc::new(Mutex::new(Heaps::of(saves.turn(), heaps))),
            read: AtomicI64::new(read),
            things: Arc::new(Mutex::new(Things::of(shelves))),
            shared: Arc::new(Mutex::new(Shared::of(shared))),
            saves,
            zone: format!("{:016x}{:016x}", drawn(), drawn()),
            loads: AtomicU64::default(),
            door: tokio::sync::Mutex::default(),
            pen: tokio::sync::Mutex::default(),
            puts: tokio::sync::RwLock::default(),
            swaps: Arc::default(),
            stopping: AtomicBool::default(),
            all: Mutex::default(),
            wake: Arc::default(),
            lays: Arc::default(),
            written: AtomicU64::default(),
            fell: AtomicU64::default(),
        })
    }

    pub fn find(&self, key: &Key) -> Option<Arc<Character>> {
        locked(&self.all).get(key).cloned()
    }

    /// Whether `page` is to give way, as another has played since: its world is of before that.
    pub fn outlived(held: &Held, page: u32) -> bool {
        locked(&held.0.state).sheet.outlived(page)
    }

    /// Whether a page that played a character has given way to another since.
    pub fn passed(&self, key: &Key, page: u32) -> bool {
        self.find(key)
            .is_some_and(|c| locked(&c.state).sheet.outlived(page))
    }

    /// The character `page` is to play: as it is here, or else from the disk.
    pub async fn take(
        self: &Arc<Self>,
        account: &str,
        slot: u8,
        page: u32,
    ) -> anyhow::Result<Held> {
        let _door = self.door.lock().await;
        anyhow::ensure!(!self.stopping.load(Relaxed), "the zone is stopping");
        let key = (account.to_owned(), slot);
        // Under the lock it is let go by, so it cannot go in between.
        let here = locked(&self.all).get(&key).cloned().map(Held::of);
        if let Some(held) = here {
            let (saves, of) = (self.saves.clone(), held.0.clone());
            let own = off(move || saves.holds(&of.key.0, of.key.1, &of.hold)).await?;
            let other = {
                let state = locked(&held.0.state);
                state.unborn && !state.sheet.knows(page)
            };
            if own && !other {
                return Ok(held);
            }
            self.write().await?;
        }
        let hold = format!("{}-{}", self.zone, self.loads.fetch_add(1, Relaxed));
        let (saves, by, of) = (self.saves.clone(), hold.clone(), key.clone());
        let loaded = off(move || saves.load(&of.0, of.1, &by, page)).await?;
        {
            // What it laid where it was played before is there for its first deed.
            let _pen = self.pen.lock().await;
            self.reads().await?;
        }
        let character = Arc::new(Character {
            key: key.clone(),
            hold,
            swaps: self.swaps.clone(),
            state: Mutex::new(State {
                kept: loaded.sheet.pages.clone(),
                kept_ms: loaded.sheet_ms,
                changed_ms: loaded.sheet_ms,
                sheet: loaded.sheet,
                own: loaded.own,
                made_ms: loaded.made_ms,
                takes: Vec::new(),
                shelved: Vec::new(),
                shifts: Vec::new(),
                trail: Trail::default(),
                told: loaded.said.told,
                settled: loaded.said.settled,
                undo: None,
                bond: None,
                traded: None,
                filling: loaded.filling,
                sheets: 0,
                fell: Vec::new(),
                unborn: loaded.unborn,
                version: 0,
                changed: None,
                lost: false,
                anew: false,
                sockets: 0,
                left: None,
            }),
            shared: self.shared.clone(),
            things: self.things.clone(),
            heaps: self.heaps.clone(),
            wake: self.wake.clone(),
            lays: self.lays.clone(),
        });
        let held = Held::of(character.clone());
        let before = locked(&self.all).insert(key, character);
        if let Some(before) = before {
            before.loses();
        }
        Ok(held)
    }

    /// Has the trade that one of theirs is in be on the disk, or undone.
    pub async fn unbinds(self: &Arc<Self>, account: &str) -> anyhow::Result<()> {
        let bound = |c: &Arc<Character>| c.key.0 == account && locked(&c.state).bond.is_some();
        let any = locked(&self.all).values().any(bound);
        if any { self.write().await } else { Ok(()) }
    }

    /// Puts the sheets of those played here in place of the disk's, but for one with what may still be another's.
    pub fn over(&self, account: &str, all: &mut [Kept]) {
        for kept in all.iter_mut().filter(|k| k.sheet.is_some()) {
            if let Some(c) = self.find(&(account.to_owned(), kept.slot))
                && kept.holder.as_ref() == Some(&c.hold)
            {
                let state = locked(&c.state);
                if !state.lost && state.bond.is_none() {
                    kept.sheet = Some(state.sheet.clone());
                    kept.sheet_ms = Some(state.changed_ms);
                    kept.fresh = false;
                }
            }
        }
    }

    /// Its first save is in; `adopted` is what it has by that, for one who came along with a guest.
    pub fn born(&self, account: &str, slot: u8, adopted: Option<Sheet>) {
        let Some(c) = self.find(&(account.to_owned(), slot)) else {
            return;
        };
        let mut state = locked(&c.state);
        if !std::mem::take(&mut state.unborn) {
            return;
        }
        if let Some(adopted) = adopted {
            let pages = std::mem::take(&mut state.sheet.pages);
            let denied = std::mem::take(&mut state.sheet.denied);
            state.sheet = Sheet {
                pages,
                denied,
                ..adopted
            };
            c.world(|world| state.gives_back(world));
            (state.own, state.made_ms) = (Own::default(), -now_ms());
            state.sheets += 1;
            state.anew = true;
        }
        state.touch();
    }

    /// A save of it was kept that says so of itself.
    pub fn saved(&self, key: &Key, said: Said) {
        if let Some(c) = self.find(key) {
            let mut state = locked(&c.state);
            if let Some(told) = said.told {
                state.told = Some(told);
                state.sheet.saved(told);
            }
            state.sheet.settles(&said.settled);
            state.settled = said.settled;
        }
    }

    /// Has a character that was erased, or is another's, never written again.
    pub fn forget(&self, character: &Arc<Character>) {
        let mut all = locked(&self.all);
        character.loses();
        if all
            .get(&character.key)
            .is_some_and(|c| Arc::ptr_eq(c, character))
        {
            all.remove(&character.key);
        }
    }

    /// Writes all that has changed, and lets go of whoever left a while ago.
    pub async fn write(self: &Arc<Self>) -> anyhow::Result<()> {
        // Ends even if whoever asked does not wait, so that the pen is held for as long.
        let live = self.clone();
        tokio::spawn(async move { live.write_all().await }).await?
    }

    async fn write_all(&self) -> anyhow::Result<()> {
        let _pen = self.pen.lock().await;
        let mut tries = 1;
        while !self.write_once().await? {
            anyhow::ensure!(tries < TRIES, "another zone goes on being first");
            tries += 1;
        }
        if self.stopping.load(Relaxed) {
            // Of what was only now put in the file, there may be more to tell it.
            self.write_once().await?;
        }
        locked(&self.all).retain(|_, c| {
            let state = locked(&c.state);
            state.sockets > 0
                || state.changed.is_some()
                || state.left.is_none_or(|l| l.elapsed() < STAYS)
        });
        Ok(())
    }

    /// Learns what another zone did to the ground since it last did. The pen is held.
    async fn reads(&self) -> anyhow::Result<()> {
        let (saves, at) = (self.saves.clone(), self.read.load(Relaxed));
        if let Some((at, all)) = off(move || saves.heaps(Some(at))).await? {
            locked(&self.heaps).is(all);
            self.read.store(at, Relaxed);
        }
        Ok(())
    }

    /// Returns whether all of it stood.
    async fn write_once(&self) -> anyhow::Result<bool> {
        self.reads().await?;
        let asides = locked(&self.things).asides();
        if !asides.is_empty() {
            let (saves, few, ms) = (self.saves.clone(), asides.len(), now_ms());
            let short = off(move || saves.asides(&asides, ms)).await?;
            let mut things = locked(&self.things);
            things.asided(few);
            things.corrects(short);
        }
        let began = Instant::now();
        let (writes, begun): (Vec<_>, Vec<_>) = (self.gathers().into_iter())
            .map(|group| group.into_iter().unzip::<_, _, Vec<_>, Vec<_>>())
            .unzip();
        let renewals = locked(&self.shared).renewals(self.stopping.load(Relaxed));
        if writes.is_empty() && renewals.is_empty() {
            return Ok(true);
        }
        let ms = now_ms();
        let saves = self.saves.clone();
        let (writes, renewals, done) = off(move || {
            let done = saves.write(&writes, &renewals, ms)?;
            Ok((writes, renewals, done))
        })
        .await?;
        locked(&self.shared).renewed(&renewals);
        let mut stood = true;
        let mut falls = Vec::new();
        for ((writes, begun), done) in writes.into_iter().zip(begun).zip(done) {
            let all = done.iter().all(|d| *d == Wrote::Done);
            let both: Vec<_> = begun.iter().map(|b| b.character.clone()).collect();
            for ((write, begun), done) in writes.into_iter().zip(begun).zip(done) {
                stood &= self.wrote(write, begun, done, (began, ms), &mut falls);
            }
            if both.len() > 1 {
                stood &= all;
                if all {
                    for character in both {
                        let mut state = locked(&character.state);
                        (state.bond, state.traded) = (None, Some(true));
                    }
                } else {
                    falls.push((both[0].clone(), None));
                }
            }
        }
        // Only now, as what one had may be weighed again only once it is known what of it is on the disk.
        for (c, sheets) in falls {
            self.falls(&c, sheets);
        }
        Ok(stood)
    }

    /// All that has changed, as it is at one moment, with those together that are written together.
    fn gathers(&self) -> Vec<Vec<(Write, Begun)>> {
        let all: Vec<_> = locked(&self.all).values().cloned().collect();
        let swaps = locked(&self.swaps);
        for one in &all {
            let Some(other) = locked(&one.state).bond.clone() else {
                continue;
            };
            let whole = both(one, &other).iter().all(|s| s.swapped());
            if !whole {
                self.fell.fetch_add(parts(one, &swaps) as u64, Relaxed);
            }
        }
        let mut groups = Vec::new();
        for one in &all {
            let state = locked(&one.state);
            if let Some(other) = state.bond.clone() {
                drop(state);
                if one.key < other.key {
                    let states = both(one, &other);
                    let two = [one, &other].into_iter().zip(&states);
                    groups.push(two.map(|(c, s)| Begun::of(c, s)).collect());
                }
            } else if state.changed.is_some() && !state.lost {
                groups.push(vec![Begun::of(one, &state)]);
            }
        }
        groups
    }

    /// Undoes the trade one is in. One in none has all weighed again that may not stand, if theirs is still that sheet.
    fn falls(&self, one: &Arc<Character>, sheets: Option<u64>) {
        let mut state = locked(&one.state);
        let fell = if state.bond.is_some() {
            drop(state);
            parts(one, &locked(&self.swaps))
        } else if !state.lost && sheets == Some(state.sheets) {
            let before = state.fell.len();
            one.world(|world| state.again(world));
            let fell = state.fell.len() - before;
            tracing::info!("{fell} deeds did not stand: another zone was first");
            fell
        } else {
            return;
        };
        self.fell.fetch_add(fell as u64, Relaxed);
    }

    /// Takes in what became of one write, and who is to go through `falls` for it. Returns whether it is not to be tried again at once.
    fn wrote(
        &self,
        write: Write,
        begun: Begun,
        done: Wrote,
        (began, ms): (Instant, i64),
        falls: &mut Vec<(Arc<Character>, Option<u64>)>,
    ) -> bool {
        let c = &begun.character;
        let filed = match done {
            Wrote::Lost => {
                tracing::info!("a character went on elsewhere, or was erased");
                self.forget(c);
                falls.push((c.clone(), None));
                return true;
            }
            Wrote::Parted => return false,
            Wrote::Failed => return true,
            Wrote::Done => None,
            Wrote::Short(filed, spots, found) => Some((filed, spots, found)),
        };
        if let Some((filed, spots, found)) = filed {
            c.world(|world| {
                filed.into_iter().for_each(|f| world.shared.corrects(f));
                world.things.corrects(spots);
                world.heaps.corrects(found);
            });
            falls.push((c.clone(), Some(begun.sheets)));
            return false;
        }
        let mut state = locked(&c.state);
        let same = !state.lost && state.sheets == begun.sheets;
        self.written.fetch_add(1, Relaxed);
        c.world(|world| {
            world.shared.files(&write.takes, same);
            world.things.filed(world.who, &write.shelved, same);
            world.heaps.files(&write.shifts, same);
        });
        if !state.lost {
            state.kept.clone_from(&write.sheet.pages);
            state.kept_ms = ms;
            state.changed = (state.version != begun.version).then_some(began);
            if same {
                state.settles(write, begun.deeds, begun.own);
            }
        }
        true
    }

    /// Goes on writing for as long as the zone runs.
    pub async fn writes(self: Arc<Self>) {
        loop {
            tokio::select! {
                () = sleep(WRITES) => {}
                () = self.wake.notified() => sleep(SOON).await,
                () = self.lays.notified() => tokio::select! {
                    () = sleep(SEEN) => {}
                    () = self.wake.notified() => sleep(SOON).await,
                },
            }
            if let Err(e) = self.write().await {
                tracing::error!(
                    "the characters could not be written, and will be tried again: {e:#}"
                );
                sleep(AGAIN).await;
            }
        }
    }

    /// Loads no more from here on.
    pub fn stop(&self) {
        self.stopping.store(true, Relaxed);
    }

    /// Writes all there is, trying again until `within` is over.
    pub async fn last(self: &Arc<Self>, within: Duration) {
        self.stop();
        let done = tokio::time::timeout(within, async {
            drop(self.door.lock().await);
            while let Err(e) = self.write().await {
                tracing::error!("the characters could not be written at the end: {e:#}");
                sleep(AGAIN).await;
            }
        });
        if done.await.is_err() {
            let (_, unwritten) = self.count();
            tracing::error!("the zone stops with changes unwritten for {unwritten:.1} s");
        }
    }

    /// How many are played, or were a moment ago, and how long the oldest change has waited, in seconds.
    pub fn count(&self) -> (usize, f64) {
        let all = locked(&self.all);
        let waited = all
            .values()
            .filter_map(|c| locked(&c.state).changed)
            .map(|at| at.elapsed().as_secs_f64())
            .fold(0.0, f64::max);
        (all.len(), waited)
    }
}

async fn off<T: Send + 'static>(
    does: impl FnOnce() -> anyhow::Result<T> + Send + 'static,
) -> anyhow::Result<T> {
    tokio::task::spawn_blocking(does).await?
}

/// How many kinds of deeds and of sources there are, with the one that is none.
pub const KINDS: usize = ZoneDeedKind::Moved as usize + 1;
pub const SOURCES: usize = ZoneSourceKind::Bounty as usize + 1;
/// The places something is moved between, those that are no source last.
pub const PLACES: usize = SOURCES + 3;
const BAG: usize = SOURCES;
const SHELF: usize = SOURCES + 1;
const GROUND: usize = SOURCES + 2;

/// What one of `PLACES` is called, if it is no source.
pub fn placed(place: usize) -> Option<&'static str> {
    match place {
        BAG => Some("bag"),
        SHELF => Some("shelf"),
        GROUND => Some("ground"),
        _ => None,
    }
}

/// Counts deeds, and tells the log of those refused, but only so often.
pub struct Tally {
    /// By `ZoneDeedKind`.
    pub deeds: [u64; KINDS],
    pub refused: [u64; KINDS],
    /// Those of `MOVED` that were refused, by `PLACES` and `REASONS`.
    pub unmoved: [[u64; REASONS.len()]; PLACES],
    pub guard: Guard,
    since: Instant,
    lines: u32,
    unsaid: u64,
}

impl Default for Tally {
    fn default() -> Self {
        Self {
            deeds: [0; KINDS],
            refused: [0; KINDS],
            unmoved: [[0; REASONS.len()]; PLACES],
            guard: Guard::default(),
            since: Instant::now(),
            lines: 0,
            unsaid: 0,
        }
    }
}

impl Tally {
    fn refuses(&mut self, deed: &ZoneDeed, player: PlayerId, page: u32, why: &str) {
        self.refused[deed.kind() as usize] += 1;
        if deed.kind() == ZoneDeedKind::Moved {
            let of = |place: &Option<ZonePlace>| match place.as_ref()?.place.as_ref()? {
                zone_place::Place::Source(s) => Some(s.kind() as usize),
                zone_place::Place::Bag(_) => Some(BAG),
                zone_place::Place::Shelf(_) => Some(SHELF),
                zone_place::Place::Lying(_) => Some(GROUND),
            };
            let place = of(&deed.from).or_else(|| of(&deed.to)).unwrap_or(0);
            self.unmoved[place][reason(why)] += 1;
        }
        if self.since.elapsed() >= QUIET {
            if self.unsaid > 0 {
                tracing::warn!("{} more deeds were refused", self.unsaid);
            }
            (self.since, self.lines, self.unsaid) = (Instant::now(), 0, 0);
        }
        if self.lines == LINES {
            self.unsaid += 1;
            return;
        }
        self.lines += 1;
        let said = |r: &str| if is_ref(r) { r.to_owned() } else { "?".into() };
        let refs: Vec<_> = (deed.changes.iter().take(REFS))
            .map(|c| format!("{}{:+}", said(&c.r#ref), c.by))
            .chain(
                (deed.learnt.iter().take(REFS)).map(|l| format!("{} xp{:+}", said(&l.skill), l.xp)),
            )
            .collect();
        tracing::warn!(
            player,
            page,
            kind = deed.kind().as_str_name(),
            by = said(&deed.by),
            from = deed.from.as_ref().map(whence),
            to = deed.to.as_ref().map(whence),
            refs = refs.join(" "),
            "a deed was refused: {why}"
        );
    }
}

/// A place as the log has it.
fn whence(at: &ZonePlace) -> String {
    let few = |text: &str| text.chars().take(48).collect::<String>();
    match &at.place {
        Some(zone_place::Place::Source(s)) => format!("{:?} {:?}", s.kind(), few(&s.id)),
        Some(zone_place::Place::Bag(name)) => format!("bag {:?}", few(name)),
        Some(zone_place::Place::Shelf(s)) => format!(
            "shelf {:?} {:?}",
            few(&s.house),
            s.at.as_ref().map(|at| match at {
                zone_shelf::At::Take(id) => (*id, 0),
                zone_shelf::At::Put(put) => (put.into, put.slot),
            })
        ),
        Some(zone_place::Place::Lying(ZoneLying {
            heap,
            page,
            seq,
            number,
        })) => format!("ground {heap} {page}:{seq} {number}"),
        None => "?".into(),
    }
}

/// What a tick has a player answered with.
#[derive(Debug, PartialEq, Eq)]
pub enum Goes {
    On,
    /// It is played elsewhere, or erased.
    Lost,
    /// They do not hear what they are told.
    Deaf,
}

/// A seated player's character, and what they are still to be told of it.
pub struct Plays {
    held: Held,
    page: u32,
    tells: mpsc::Sender<Bytes>,
    /// Deeds that came and wait until something may be laid or taken again.
    waits: VecDeque<ZoneDeed>,
    /// The heaps they are to be told of with the next answer.
    named: BTreeSet<Which>,
    /// The pages owed an answer, with those of their deeds that were refused.
    owed: BTreeMap<u32, Vec<u32>>,
    whole: bool,
    waited: u32,
    /// Earlier pages with deeds they have not been told are on the disk.
    earlier: BTreeSet<u32>,
    told_ms: i64,
    /// When the page last told of a deed, or joined.
    heard: Instant,
    /// What they are told of their trade once it is on the disk.
    deal: Option<ZoneTable>,
    /// Whether they could not be told of a trade.
    deaf: bool,
}

/// What came of two who agreed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    /// It has changed hands, though not on the disk.
    Done,
    /// Not yet, for no fault of theirs.
    Later,
    NoRoom,
    TooNew,
    Unsettled,
    /// One of the two is not there to trade any more.
    Over,
    /// One of the two has a trade of that number, or their save.
    Known,
}

impl Plays {
    /// The first answer tells of the earlier pages' deeds, and then all of the sheet.
    pub fn new(held: Held, page: u32, tells: mpsc::Sender<Bytes>) -> Self {
        let mut state = locked(&held.0.state);
        state.sheet.meets(page);
        let (place, since) = (state.sheet.place, state.changed_ms);
        state.trail.joins(place, since, now_ms());
        state.touch();
        let denied = |page| {
            let all = state.sheet.denied.iter().filter(move |d| d.0 == page);
            all.map(|d| d.1).collect()
        };
        let pages = state.sheet.pages.iter().map(|p| p.0);
        let owed = pages.map(|p| (p, denied(p))).collect();
        let unkept = (state.sheet.pages.iter())
            .filter(|p| p.0 != page && of(&state.kept, p.0) < p.1)
            .map(|p| p.0);
        let earlier = unkept.collect();
        let told_ms = state.kept_ms;
        drop(state);
        Self {
            held,
            page,
            tells,
            waits: VecDeque::new(),
            named: BTreeSet::new(),
            owed,
            whole: true,
            waited: ANSWERS,
            earlier,
            told_ms,
            heard: Instant::now(),
            deal: None,
            deaf: false,
        }
    }

    /// Whether they may trade. What one has whose slot has no save yet can still be replaced.
    pub fn trades(&self) -> bool {
        let state = locked(&self.held.0.state);
        let busy = state.bond.is_some() || state.traded.is_some() || state.sheet.dealt();
        !(busy || state.lost || state.unborn)
    }

    /// Whose it is.
    pub fn key(&self) -> &Key {
        &self.held.0.key
    }

    /// As `Sheet::cuts`.
    pub fn cuts(&self, offer: &mut Vec<Loose>) -> bool {
        locked(&self.held.0.state).sheet.cuts(offer)
    }

    pub fn tables(&mut self, table: ZoneTable) {
        let frame = framed(zone_server_message::Message::Table(table));
        self.deaf |= self.tells.try_send(frame).is_err();
    }

    /// Has all that two give each other change hands in memory, for both or neither. `gathers` has it
    /// written, and each is told of it by `answers` only after that, with what is in `deals`.
    pub fn swaps(two: [&mut Self; 2], gives: [&[Loose]; 2], deals: [ZoneTable; 2]) -> Struck {
        let [one, other] = [&two[0].held.0, &two[1].held.0].map(Arc::clone);
        if one.key == other.key {
            return Struck::Over;
        }
        // It is held for as long as all are copied, which no tick is to wait for.
        let _swaps = match one.swaps.try_lock() {
            Ok(held) => held,
            Err(TryLockError::Poisoned(held)) => held.into_inner(),
            Err(TryLockError::WouldBlock) => return Struck::Later,
        };
        let [mut a, mut b] = both(&one, &other);
        let states = [&*a, &*b];
        if states.iter().any(|s| s.lost || s.unborn || s.sheet.dealt()) {
            return Struck::Over;
        }
        let table = deals[0].table;
        let deal = |s: &State| s.sheet.deals.iter().any(|d| d.table == table);
        if states.iter().any(|s| deal(s) || s.settled.contains(&table)) {
            return Struck::Known;
        }
        let waits = |s: &&State| {
            let full = s.undo.as_ref().is_some_and(|u| u.deeds.len() >= WAITING);
            // What came to them before the bags are filled would be taken for something out of those.
            full || s.sheet.bags.is_none() || s.bond.is_some() || s.traded.is_some()
        };
        if states.iter().any(waits) {
            return Struck::Later;
        }
        let ms = now_ms();
        let after = |i: usize| {
            let young = states[1 - i].young(ms);
            (states[i].sheet).traded(table, [gives[i], gives[1 - i]], young, ms)
        };
        let (hers, his) = match (after(0), after(1)) {
            (Ok(hers), Ok(his)) => (hers, his),
            (Err(Untraded::Short), _) | (_, Err(Untraded::Short)) => return Struck::Later,
            (Err(Untraded::NoRoom), _) | (_, Err(Untraded::NoRoom)) => return Struck::NoRoom,
            (Err(Untraded::TooNew), _) | (_, Err(Untraded::TooNew)) => return Struck::TooNew,
            _ => return Struck::Unsettled,
        };
        a.swaps(hers, &other);
        b.swaps(his, &one);
        for (plays, deal) in two.into_iter().zip(deals) {
            plays.deal = Some(deal);
        }
        one.wake.notify_one();
        Struck::Done
    }

    /// Whether deeds of theirs wait, and more are to be left where they are.
    pub fn waits(&self) -> bool {
        !self.waits.is_empty()
    }

    pub fn weigh(&mut self, deeds: Vec<ZoneDeed>, afoot: &Afoot, tally: &mut Tally) {
        let of = self.held.0.clone();
        let mut state = locked(&of.state);
        if state.lost {
            return;
        }
        let when = When {
            ms: now_ms(),
            hours: afoot.hours,
        };
        if let Some(place) = &afoot.place {
            state.trail.goes(when.ms, place, &afoot.allies);
        }
        let stands = afoot.place.filter(|at| !at.below);
        let stands = stands.map_or(Stands::Nowhere, |at| Stands::At(at.foot));
        let stood = Stood::At(stands, afoot.player);
        self.waits.extend(deeds);
        if !self.waits.is_empty() {
            self.heard = Instant::now();
        } else if self.heard.elapsed() >= BEGINS && state.fills() {
            self.whole = true;
            self.owed.entry(self.page).or_default();
        }
        while let Some(deed) = self.waits.pop_front() {
            let page = if deed.page == 0 { self.page } else { deed.page };
            let account = &of.key.0;
            let grounds = grounds(&deed) && deed.seq > state.sheet.ack(page);
            if grounds && !locked(&of.heaps).may(account, when.ms) {
                self.waits.push_front(deed);
                break;
            }
            let owed = self.owed.entry(page).or_default();
            if page != self.page {
                self.earlier.insert(page);
                self.whole = true;
            }
            let new = deed.seq > state.sheet.ack(page);
            // What the save has in it was done before the bags were as it says.
            let after = |f: &Filling| f.precedes(page, deed.seq).unwrap_or(page == self.page);
            if new && state.filling.as_ref().is_some_and(after) && state.fills() {
                self.whole = true;
            }
            let leaves = new && altar::asked(&deed);
            let finds = state.sheet.found(page, &deed);
            let weighed = match altar::denies(&deed, afoot).filter(|_| leaves) {
                Some(why) => {
                    state.sheet.passes(page, deed.seq);
                    Weighed::Refused(why)
                }
                None => of.world(|world| state.weighs(page, &deed, (when, stood), world)),
            };
            // They wait for it to be on the disk.
            if leaves {
                of.wake.notify_one();
            }
            let laid = deed.heap.is_some();
            if laid && !matches!(weighed, Weighed::Refused(_)) {
                self.named.insert(Which::Laid(page, deed.seq));
            }
            match weighed {
                Weighed::Again => continue,
                Weighed::Done if grounds => locked(&of.heaps).did(account, when.ms),
                Weighed::Done => {}
                Weighed::Refused(why) => {
                    if leaves {
                        state.sheet.denies(page, deed.seq);
                    }
                    owed.push(deed.seq);
                    self.whole = true;
                    self.named.extend(lifted(&deed, page));
                    tally.refuses(&deed, afoot.player, page, why);
                }
            }
            if !matches!(weighed, Weighed::Refused(_)) {
                let knows = |page| state.sheet.pages.iter().any(|p| p.0 == page);
                (tally.guard).hears(&of.key, page, &deed, finds, knows, when.ms);
            }
            tally.deeds[deed.kind() as usize] += 1;
            state.touch();
        }
        if !state.shelved.is_empty() {
            of.wake.notify_one();
        }
        if (state.shifts.iter()).any(|s| matches!(s, Shift::Lays(_))) {
            of.lays.notify_one();
        }
    }

    pub fn is(&mut self, vitals: Option<ZoneVitals>, place: Option<Place>) {
        let mut state = locked(&self.held.0.state);
        let before = (state.sheet.vitals, state.sheet.place);
        if let Some(vitals) = vitals {
            state.sheet.feels(&vitals);
        }
        state.sheet.place = place.or(state.sheet.place);
        if (state.sheet.vitals, state.sheet.place) != before {
            state.touch();
        }
    }

    /// Tells the player what they are owed. `lies` goes only with the answer to all that was weighed, so that the page knows which deeds are in it.
    pub fn answers(&mut self, lies: impl FnOnce(&BTreeSet<Which>, bool) -> Option<Bytes>) -> Goes {
        let mut state = locked(&self.held.0.state);
        if state.lost {
            return Goes::Lost;
        }
        if self.deaf {
            return Goes::Deaf;
        }
        // A house's yes is never taken back, nor is a trade, so it waits until it is on the disk, and all with it.
        if !state.shelved.is_empty() || state.bond.is_some() {
            return Goes::On;
        }
        // Nor may an altar's no be forgotten by a zone that is killed once the page has heard it.
        if (state.sheet.denied.iter()).any(|d| of(&state.kept, d.0) < d.1) {
            return Goes::On;
        }
        if let Some(stood) = state.traded.take() {
            if let Some(deal) = self.deal.take() {
                let deal = if stood { deal } else { ended(deal.player) };
                let frame = framed(zone_server_message::Message::Table(deal));
                if self.tells.try_send(frame).is_err() {
                    return Goes::Deaf;
                }
            }
            self.whole = true;
            self.owed.entry(self.page).or_default();
            self.waited = ANSWERS;
        }
        if std::mem::take(&mut state.anew) {
            self.whole = true;
            self.owed.entry(self.page).or_default();
        }
        for (page, seq, named) in std::mem::take(&mut state.fell) {
            self.named.extend(named);
            self.owed.entry(page).or_default().push(seq);
            self.whole = true;
            if page != self.page {
                self.earlier.insert(page);
            }
        }
        if state.kept_ms != self.told_ms {
            self.told_ms = state.kept_ms;
            self.owed.entry(self.page).or_default();
            for page in std::mem::take(&mut self.earlier) {
                self.owed.entry(page).or_default();
                if of(&state.kept, page) < state.sheet.ack(page) {
                    self.earlier.insert(page);
                }
            }
        }
        self.waited += 1;
        if !self.owed.is_empty() && self.waited < ANSWERS {
            return Goes::On;
        }
        self.waited = 0;
        let room = self.tells.capacity() > OWNS / 2;
        let lies = lies(&std::mem::take(&mut self.named), room);
        if lies.is_some_and(|frame| self.tells.try_send(frame).is_err()) {
            return Goes::Deaf;
        }
        if self.owed.is_empty() {
            return Goes::On;
        }
        let whole = std::mem::take(&mut self.whole);
        let mut owed = std::mem::take(&mut self.owed);
        // The sheet has what all of them did in it, so it goes after the rest.
        let last = owed.remove(&self.page);
        let last = (whole || last.is_some()).then(|| (self.page, last.unwrap_or_default()));
        for (page, refused) in owed.into_iter().chain(last) {
            let own = ZoneOwn {
                ack: state.sheet.ack(page),
                refused,
                sheet: (whole && page == self.page).then(|| state.sheet.wire()),
                kept: of(&state.kept, page),
                kept_ms: state.kept_ms as u64,
                page,
            };
            let frame = framed(zone_server_message::Message::Own(own));
            if self.tells.try_send(frame).is_err() {
                return Goes::Deaf;
            }
        }
        Goes::On
    }
}

/// That a trade with that player came to nothing.
pub fn ended(player: PlayerId) -> ZoneTable {
    ZoneTable {
        stands: ZoneTableStands::Ended.into(),
        player,
        ..ZoneTable::default()
    }
}

fn of(pages: &[(u32, u32)], page: u32) -> u32 {
    pages.iter().find(|p| p.0 == page).map_or(0, |p| p.1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::saves::Does;
    use crate::sources;
    use crate::things::tests::laid;
    use kbve_proto::kbve::chuckrpg::v1::{ZoneChange, ZoneServerMessage, ZoneShelf, ZoneSource};
    use prost::Message as _;

    pub fn live(name: &str) -> (std::path::PathBuf, Saves, Arc<Live>) {
        let path = std::env::temp_dir().join(format!("psx-live-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let saves = Saves::open(&path).unwrap();
        (path, saves.clone(), Live::new(saves))
    }

    /// Held by one more socket.
    pub fn held(character: &Arc<Character>) -> Held {
        Held::of(character.clone())
    }

    fn stands(held: &Held, x: f32) {
        let mut state = locked(&held.0.state);
        state.sheet.place = Some(Place {
            foot: [x, 0.0, 0.0],
            ..Place::default()
        });
        state.touch();
    }

    fn x(sheet: &Sheet) -> Option<f32> {
        sheet.place.map(|p| p.foot[0])
    }

    #[test]
    fn the_log_says_of_what_was_refused_which_player_and_page_it_was() {
        #[derive(Clone, Default)]
        struct Log(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Log {
            fn write(&mut self, some: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend(some);
                Ok(some.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let log = Log::default();
        let to = log.clone();
        let logs = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || to.clone())
            .finish();
        tracing::subscriber::with_default(logs, || {
            Tally::default().refuses(&ZoneDeed::default(), 41, 977, "not here");
        });
        let said = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        for part in ["a deed was refused: not here", "player=41", "page=977"] {
            assert!(said.contains(part), "{part} in {said}");
        }
    }

    #[tokio::test]
    async fn a_character_goes_on_in_memory_until_another_zone_has_it() {
        let (path, saves, old) = live("on");
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let first = old.take("a", 0, 1).await.unwrap();
        stands(&first, 1.0);
        let second = old.take("a", 0, 2).await.unwrap();
        assert!(Arc::ptr_eq(&first.0, &second.0));
        assert!(old.count().1 > 0.0);
        old.write().await.unwrap();
        assert_eq!(old.count(), (1, 0.0));

        let new = Live::new(Saves::open(&path).unwrap());
        let third = new.take("a", 0, 3).await.unwrap();
        assert_eq!(x(&locked(&third.0.state).sheet), Some(1.0));
        stands(&first, 2.0);
        stands(&third, 3.0);
        new.write().await.unwrap();
        old.write().await.unwrap();
        assert!(locked(&first.0.state).lost);
        assert_eq!(old.count().0, 0);
        // Back again: from the disk, and not as it was here.
        let back = old.take("a", 0, 1).await.unwrap();
        assert_eq!(x(&locked(&back.0.state).sheet), Some(3.0));
        old.stop();
        assert!(old.take("a", 0, 1).await.is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_was_written_during_a_change_is_written_again_and_who_left_stays_a_minute() {
        let (path, saves, live) = live("stays");
        let held = live.take("a", 0, 1).await.unwrap();
        stands(&held, 1.0);
        let writing = live.write();
        stands(&held, 2.0);
        writing.await.unwrap();
        live.write().await.unwrap();
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        assert_eq!(
            x(saves.all("a").unwrap()[0].sheet.as_ref().unwrap()),
            Some(2.0)
        );
        let character = held.0.clone();
        drop(held);
        live.write().await.unwrap();
        assert_eq!(live.count().0, 1);
        locked(&character.state).left = Instant::now().checked_sub(STAYS);
        live.write().await.unwrap();
        assert_eq!(live.count().0, 0);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_guest_who_joined_before_their_save_is_told_what_came_along() {
        let (path, _, live) = live("born");
        let held = live.take("a", 0, 1).await.unwrap();
        let (tells, mut own) = mpsc::channel(OWNS);
        let mut plays = Plays::new(held, 1, tells);
        assert_eq!(plays.answer(), Goes::On);
        assert!(own.try_recv().is_ok());
        let adopted = Sheet {
            have: [("coin".to_owned(), 9)].into(),
            ..Sheet::default()
        };
        live.born("a", 0, Some(adopted.clone()));
        live.born("a", 0, Some(Sheet::default()));
        let pages = vec![(1, 0)];
        let adopted = Sheet { pages, ..adopted };
        assert_eq!(locked(&plays.held.0.state).sheet, adopted);
        for _ in 0..ANSWERS {
            assert!(own.try_recv().is_err());
            plays.answer();
        }
        assert!(own.try_recv().is_ok());
        live.forget(&live.find(&("a".into(), 0)).unwrap());
        assert_eq!(plays.answer(), Goes::Lost);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_could_not_be_written_waits_until_it_can() {
        let (path, saves, live) = live("fails");
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let held = live.take("a", 0, 1).await.unwrap();
        stands(&held, 4.0);
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch("ALTER TABLE character RENAME TO elsewhere")
            .unwrap();
        assert!(live.write().await.is_err());
        assert!(live.count().1 > 0.0);
        let last = tokio::spawn({
            let live = live.clone();
            async move { live.last(Duration::from_secs(10)).await }
        });
        sleep(AGAIN * 2).await;
        other
            .execute_batch("ALTER TABLE elsewhere RENAME TO character")
            .unwrap();
        last.await.unwrap();
        assert_eq!((live.count(), live.written.load(Relaxed)), ((1, 0.0), 1));
        assert_eq!(
            x(saves.all("a").unwrap()[0].sheet.as_ref().unwrap()),
            Some(4.0)
        );
        std::fs::remove_file(path).unwrap();
    }

    /// A deed that takes `count` of the first thing a chest has, or finds as many coins if it is of none.
    pub fn takes(seq: u32, chest: Option<&str>, count: u32) -> ZoneDeed {
        let kind = ZoneSourceKind::Prop;
        let what = chest.map_or("coin", |id| sources::held(kind, id).unwrap()[0].0);
        let from = chest.map(|id| ZonePlace {
            place: Some(zone_place::Place::Source(ZoneSource {
                kind: kind.into(),
                id: id.into(),
            })),
        });
        let does = if chest.is_some() {
            ZoneDeedKind::Moved
        } else {
            ZoneDeedKind::Found
        };
        ZoneDeed {
            seq,
            kind: does.into(),
            changes: vec![ZoneChange {
                r#ref: what.into(),
                by: count as i32,
            }],
            from,
            ..Default::default()
        }
    }

    /// The first two chests with the same thing first in them, and more than one of it, with how many.
    pub fn chests() -> [(&'static str, u32); 2] {
        let kind = ZoneSourceKind::Prop;
        let of = |id| sources::held(kind, id).unwrap()[0];
        let mut all = sources::all(kind).filter(|id| of(id).0 == "coin" && of(id).1 > 2);
        [(); 2]
            .map(|()| all.next().unwrap())
            .map(|id| (id, of(id).1))
    }

    async fn plays(live: &Arc<Live>, slot: u8, page: u32) -> (Plays, mpsc::Receiver<Bytes>) {
        let held = live.take("a", slot, page).await.unwrap();
        let (tells, own) = mpsc::channel(OWNS);
        (Plays::new(held, page, tells), own)
    }

    impl Plays {
        pub fn answer(&mut self) -> Goes {
            self.answers(|_, _| None)
        }

        pub fn does(&mut self, deeds: Vec<ZoneDeed>) -> u64 {
            let mut tally = Tally::default();
            self.weigh(deeds, &Afoot::default(), &mut tally);
            tally.refused.iter().sum()
        }

        /// Does one where they stand at `foot`, and returns whether it was let through.
        pub fn reaches(&mut self, foot: [f32; 3], deed: ZoneDeed) -> bool {
            let mut tally = Tally::default();
            let at = Place {
                foot,
                ..Place::default()
            };
            let afoot = Afoot {
                place: Some(at),
                ..Afoot::default()
            };
            self.weigh(vec![deed], &afoot, &mut tally);
            tally.refused.iter().sum::<u64>() == 0
        }

        fn has(&self, name: &str, item: &str) -> u32 {
            let state = locked(&self.held.0.state);
            let of = match name {
                "" => &state.sheet.have,
                name => &state.sheet.bags.as_ref().unwrap()[name],
            };
            of.get(item).copied().unwrap_or(0)
        }

        pub fn count(&self, item: &str) -> u32 {
            self.has("", item)
        }

        fn filled(&self) -> bool {
            locked(&self.held.0.state).sheet.bags.is_some()
        }

        fn coins(&self) -> u32 {
            let state = locked(&self.held.0.state);
            state.sheet.have.get("coin").copied().unwrap_or(0)
        }

        fn refused(&mut self, own: &mut mpsc::Receiver<Bytes>) -> Vec<u32> {
            (0..ANSWERS).for_each(|_| assert_eq!(self.answer(), Goes::On));
            let mut all = Vec::new();
            while let Ok(frame) = own.try_recv() {
                let told = ZoneServerMessage::decode(frame).unwrap().message;
                let Some(zone_server_message::Message::Own(own)) = told else {
                    panic!()
                };
                assert!(own.refused.is_empty() || own.sheet.is_some());
                all.extend(own.refused);
            }
            all
        }
    }

    fn altar(seq: u32) -> ZoneDeed {
        let mut pays = takes(seq, None, 50);
        (pays.kind, pays.by) = (ZoneDeedKind::Used.into(), "altar".into());
        pays.changes[0].by = -50;
        pays
    }

    /// What a page is told of the deeds of `page`: the last that was weighed and the last on the disk, and the refused.
    fn told_of(
        page: u32,
        plays: &mut Plays,
        own: &mut mpsc::Receiver<Bytes>,
    ) -> Vec<(u32, u32, Vec<u32>)> {
        (0..ANSWERS).for_each(|_| assert_eq!(plays.answer(), Goes::On));
        let mut all = Vec::new();
        while let Ok(frame) = own.try_recv() {
            let told = ZoneServerMessage::decode(frame).unwrap().message;
            if let Some(zone_server_message::Message::Own(own)) = told
                && own.page == page
            {
                all.push((own.ack, own.kept, own.refused));
            }
        }
        all
    }

    #[tokio::test]
    async fn whom_an_altar_refused_is_told_so_whenever_they_join_even_by_a_zone_after_a_killed_one()
    {
        let (path, saves, first) = live("denied");
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let below = Afoot {
            place: Some(Place {
                below: true,
                ..Place::default()
            }),
            ..Afoot::default()
        };
        let fights = Afoot {
            fights: true,
            ..below.clone()
        };
        let mut tally = Tally::default();
        let (mut ann, mut own) = plays(&first, 0, 1).await;
        told_of(1, &mut ann, &mut own);
        let had = ann.coins();
        ann.weigh(vec![altar(1)], &below, &mut tally);
        first.write().await.unwrap();
        told_of(1, &mut ann, &mut own);
        // It is killed before that is on the disk, and has told nobody.
        ann.weigh(vec![altar(2)], &fights, &mut tally);
        assert_eq!(told_of(1, &mut ann, &mut own), []);

        // The page asks the next zone again. That one is killed once it has told of it.
        let second = Live::new(Saves::open(&path).unwrap());
        let (mut ann, mut own) = plays(&second, 0, 1).await;
        assert_eq!(told_of(1, &mut ann, &mut own), [(1, 1, vec![])]);
        ann.weigh(vec![altar(2)], &fights, &mut tally);
        second.write().await.unwrap();
        assert_eq!(told_of(1, &mut ann, &mut own), [(2, 2, vec![2])]);

        // Later deeds of the same page do not make a yes of it, nor does what else is refused take its place.
        let third = Live::new(Saves::open(&path).unwrap());
        let (mut ann, mut own) = plays(&third, 0, 1).await;
        assert_eq!(told_of(1, &mut ann, &mut own), [(2, 2, vec![2])]);
        let mut dear = altar(3);
        (dear.by, dear.changes[0].by) = (String::new(), -1_000_000);
        ann.weigh(vec![dear], &below, &mut tally);
        third.write().await.unwrap();
        let fourth = Live::new(Saves::open(&path).unwrap());
        for page in [1, 2] {
            let (mut ann, mut own) = plays(&fourth, 0, page).await;
            assert_eq!(
                told_of(1, &mut ann, &mut own),
                [(3, 3, vec![2])],
                "page {page}"
            );
            assert_eq!(ann.coins(), had - 50);
        }
        std::fs::remove_file(path).unwrap();
    }

    fn on_disk(saves: &Saves, slot: usize) -> u32 {
        let all = saves.all("a").unwrap();
        let sheet = all[slot].sheet.as_ref().unwrap();
        sheet.have.get("coin").copied().unwrap_or(0)
    }

    #[tokio::test]
    async fn what_two_zones_gave_of_one_chest_stands_for_who_was_first_on_the_disk() {
        let (path, saves, old) = live("first");
        for slot in 0..2 {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
        }
        let new = Live::new(Saves::open(&path).unwrap());
        let ((mut ann, _), (mut bob, mut told)) =
            (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        let [(chest, most), (other, _)] = chests();
        let had = bob.coins();
        let kept = old.saves.all("a").unwrap()[0].sheet.as_ref().unwrap().have["coin"];
        bob.refused(&mut told);

        assert_eq!(ann.does(vec![takes(1, Some(chest), most - 1)]), 0);
        // All but the second and the last can be, without them.
        let spent = had + 3 + most;
        let spends = |seq, by: u32| {
            let mut spends = takes(seq, None, by);
            spends.kind = ZoneDeedKind::Used.into();
            spends.changes[0].by = -(by as i32);
            spends
        };
        let deeds = vec![
            takes(1, None, 2),
            takes(2, Some(chest), most),
            takes(3, Some(other), 1),
            spends(4, 1),
            spends(5, spent - 1),
        ];
        assert_eq!(bob.does(deeds), 0);
        assert_eq!(bob.coins(), 0);
        bob.is(
            Some(ZoneVitals {
                health: 3.0,
                ..Default::default()
            }),
            None,
        );

        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut told), [2, 5]);
        assert_eq!((bob.coins(), new.fell.load(Relaxed)), (had + 2, 2));
        assert_eq!(
            (on_disk(&saves, 0), on_disk(&saves, 1)),
            (kept + most - 1, had + 2)
        );
        {
            let state = locked(&bob.held.0.state);
            assert_eq!(
                (state.sheet.ack(2), state.sheet.vitals.unwrap().health),
                (5, 3.0)
            );
            assert!(state.undo.is_none() && state.takes.is_empty());
        }

        // What is left is anyone's, and no more than that.
        assert_eq!(
            bob.does(vec![takes(6, Some(chest), 2), takes(7, Some(chest), 1)]),
            1
        );
        new.write().await.unwrap();
        assert_eq!(ann.does(vec![takes(2, Some(chest), 1)]), 0);
        old.write().await.unwrap();
        assert_eq!(old.fell.load(Relaxed), 1);
        assert_eq!(
            (on_disk(&saves, 0), on_disk(&saves, 1)),
            (kept + most - 1, had + 3)
        );
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_was_paid_for_refused_goods_is_back_when_a_deed_before_it_does_not_stand() {
        // As the allowance stood, and with more of it once all is weighed again.
        for (name, more) in [("refund", false), ("refund-more", true)] {
            let (path, saves, old) = live(name);
            for slot in 0..2 {
                saves.put("a", slot, 0, Does::Save("{}")).unwrap();
            }
            let new = Live::new(Saves::open(&path).unwrap());
            let ((mut ann, _), (mut bob, mut told)) =
                (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
            let [(chest, most), (other, _)] = chests();
            bob.refused(&mut told);
            let left = u64::from(most + 1);
            let [mut pays, mut made] = locked(&bob.held.0.state).sheet.overdoes(left, now_ms());
            let had = |plays: &Plays| locked(&plays.held.0.state).sheet.have.clone();
            let mut has = had(&bob);

            assert_eq!(ann.does(vec![takes(1, Some(chest), most)]), 0);
            (pays.seq, made.seq) = (3, 4);
            let first = [takes(1, Some(other), 1), takes(2, Some(chest), most)];
            assert_eq!(bob.does([&first[..], &[pays, made.clone()]].concat()), 1);
            assert_eq!(bob.refused(&mut told), [4]);
            *has.entry("coin".into()).or_default() += 1;
            if more {
                let mut state = locked(&bob.held.0.state);
                state.undo.as_mut().unwrap().sheet.drawn = Default::default();
            }
            old.write().await.unwrap();
            new.write().await.unwrap();
            assert_eq!(bob.refused(&mut told), [2], "{name}");
            assert_eq!(had(&bob), has, "{name}");

            // It is back once, however often the goods are told of again.
            for seq in [4, 5, 6] {
                made.seq = seq;
                assert_eq!(bob.does(vec![made.clone()]), u64::from(seq > 4));
                assert_eq!(had(&bob), has, "{name}");
            }
            new.write().await.unwrap();
            assert!(locked(&bob.held.0.state).undo.is_none());
            let all = saves.all("a").unwrap();
            assert_eq!(all[1].sheet.as_ref().unwrap().have, has, "{name}");
            std::fs::remove_file(path).unwrap();
        }
    }

    #[tokio::test]
    async fn a_deed_during_a_write_is_undone_alone() {
        let (path, saves, old) = live("during");
        for slot in 0..2 {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
        }
        let new = Live::new(Saves::open(&path).unwrap());
        let ((mut ann, _), (mut bob, mut told)) =
            (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        let [(chest, most), (other, _)] = chests();
        let had = bob.coins();
        bob.refused(&mut told);
        ann.does(vec![takes(1, Some(chest), most)]);
        old.write().await.unwrap();
        // The file is held, so that the write has begun and does not end.
        let file = rusqlite::Connection::open(&path).unwrap();
        file.execute_batch("BEGIN IMMEDIATE").unwrap();
        bob.does(vec![takes(1, Some(other), 1)]);
        let writing = tokio::spawn({
            let new = new.clone();
            async move { new.write().await }
        });
        sleep(Duration::from_millis(200)).await;
        bob.does(vec![takes(2, Some(chest), 1), takes(3, None, 4)]);
        file.execute_batch("COMMIT").unwrap();
        writing.await.unwrap().unwrap();
        assert_eq!(on_disk(&saves, 1), had + 1);
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut told), [2]);
        assert_eq!((bob.coins(), on_disk(&saves, 1)), (had + 5, had + 5));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_chest_is_as_empty_after_a_restart_and_what_is_sent_again_counts_once() {
        let (path, saves, old) = live("again");
        for slot in 0..2 {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
        }
        let (mut ann, _) = plays(&old, 0, 1).await;
        let [(chest, most), (other, _)] = chests();
        let had = ann.coins();
        ann.does(vec![takes(1, Some(chest), most)]);
        old.write().await.unwrap();
        // This one is not on the disk when the zone is gone.
        ann.does(vec![takes(2, Some(other), 1)]);

        let new = Live::new(Saves::open(&path).unwrap());
        let ((mut ann, _), (mut bob, _)) = (plays(&new, 0, 1).await, plays(&new, 1, 2).await);
        assert_eq!(ann.coins(), had + most);
        let again = vec![takes(1, Some(chest), most), takes(2, Some(other), 1)];
        assert_eq!(ann.does(again), 0);
        assert_eq!(ann.coins(), had + most + 1);
        assert_eq!(ann.does(vec![takes(3, Some(chest), 1)]), 1);
        assert_eq!(bob.does(vec![takes(1, Some(chest), 1)]), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_one_who_is_played_elsewhere_took_since_is_there_again() {
        let (path, saves, old) = live("lost");
        for slot in 0..2 {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
        }
        let ((mut ann, _), (mut bob, _)) = (plays(&old, 0, 1).await, plays(&old, 1, 2).await);
        let new = Live::new(Saves::open(&path).unwrap());
        plays(&new, 0, 3).await;
        let [(chest, most), _] = chests();
        ann.does(vec![takes(1, Some(chest), most)]);
        assert_eq!(bob.does(vec![takes(1, Some(chest), 1)]), 1);
        old.write().await.unwrap();
        assert_eq!(ann.answer(), Goes::Lost);
        assert!(saves.shared().unwrap().is_empty());
        assert_eq!(bob.does(vec![takes(2, Some(chest), most)]), 0);
        old.write().await.unwrap();
        assert_eq!(saves.shared().unwrap()[0].1["coin"], most);
        std::fs::remove_file(path).unwrap();
    }

    fn between(
        seq: u32,
        from: Option<zone_place::Place>,
        to: Option<zone_place::Place>,
        (item, by): (&str, i32),
    ) -> ZoneDeed {
        let place = |p| ZonePlace { place: Some(p) };
        ZoneDeed {
            seq,
            kind: ZoneDeedKind::Moved.into(),
            changes: vec![ZoneChange {
                r#ref: item.into(),
                by,
            }],
            from: from.map(place),
            to: to.map(place),
            ..Default::default()
        }
    }

    fn bag() -> Option<zone_place::Place> {
        Some(zone_place::Place::Bag(ALLY.into()))
    }

    const ALLY: &str = "ally 0";

    /// Takes the thing `laid` tells of, to `to`.
    fn lifts(seq: u32, to: Option<zone_place::Place>) -> ZoneDeed {
        let (house, id, item, _) = laid();
        let shelf = ZoneShelf {
            house,
            at: Some(zone_shelf::At::Take(id)),
        };
        between(seq, Some(zone_place::Place::Shelf(shelf)), to, (&item, 1))
    }

    async fn two(name: &str) -> (std::path::PathBuf, Saves, Arc<Live>, Arc<Live>) {
        let (path, saves, old) = live(name);
        for slot in 0..2 {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
        }
        let new = Live::new(Saves::open(&path).unwrap());
        (path, saves, old, new)
    }

    #[tokio::test]
    async fn of_two_at_a_shelf_one_has_it_and_hears_so_once_it_is_on_the_disk() {
        let (path, _, live, _) = two("shelf").await;
        let ((mut ann, mut hers), (mut bob, mut his)) =
            (plays(&live, 0, 1).await, plays(&live, 1, 2).await);
        ann.refused(&mut hers);
        bob.refused(&mut his);
        let (_, _, item, foot) = laid();
        assert!(ann.reaches(foot, lifts(1, None)));
        assert!(!bob.reaches(foot, lifts(1, None)));
        assert_eq!(bob.refused(&mut his), [1]);
        assert!(locked(&live.things).news().is_empty());
        for _ in 0..ANSWERS * 3 {
            assert_eq!(ann.answer(), Goes::On);
        }
        assert!(hers.try_recv().is_err(), "it may still not be so");
        live.write().await.unwrap();
        assert!(ann.refused(&mut hers).is_empty());
        assert_eq!(locked(&live.things).news().len(), 1);
        assert_eq!((ann.has("", &item), bob.has("", &item)), (1, 0));
        assert!(!bob.reaches(foot, lifts(2, None)));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn of_two_zones_one_gives_what_lies_on_a_shelf_and_all_that_came_of_it_falls() {
        let (path, saves, old, new) = two("shelves").await;
        let ((mut ann, _), (mut bob, mut his)) = (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        bob.refused(&mut his);
        let (_, _, item, foot) = laid();
        assert!(ann.reaches(foot, lifts(1, None)));
        assert!(bob.reaches(foot, lifts(1, None)));
        let uses = |seq| {
            let mut uses = between(seq, bag(), None, (&item, -1));
            uses.kind = ZoneDeedKind::Used.into();
            uses
        };
        let coins = bob.coins();
        // Into a bag, used there, and other things between.
        let after = vec![
            between(2, None, bag(), (&item, 1)),
            takes(3, None, 2),
            uses(4),
            between(5, None, bag(), ("coin", 3)),
        ];
        assert_eq!(bob.does(after), 0);
        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [1, 2, 4]);
        assert_eq!((bob.coins(), bob.has(ALLY, "coin")), (coins - 1, 3));
        assert_eq!((bob.has("", &item), bob.has(ALLY, &item)), (0, 0));
        {
            let state = locked(&bob.held.0.state);
            assert!(state.shelved.is_empty() && state.undo.is_none());
        }
        let told = locked(&new.things).all();
        assert_eq!((told.len(), &told), (1, &locked(&old.things).all()));

        // A restart knows of it, and what is sent again counts once.
        let next = Live::new(saves);
        assert_eq!(locked(&next.things).all(), told);
        let (mut ann, _) = plays(&next, 0, 1).await;
        assert!(ann.reaches(foot, lifts(1, None)));
        assert_eq!(ann.has("", &item), 1);
        assert!(!ann.reaches(foot, lifts(2, None)));
        let (mut bob, _) = plays(&next, 1, 2).await;
        assert!(!bob.reaches(foot, lifts(6, bag())));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_was_put_down_and_did_not_stay_is_had_again() {
        let (path, saves, old, new) = two("puts").await;
        let (house, put, id, foot) = crate::things::tests::free();
        let shelf = |at| {
            let house = house.clone();
            Some(zone_place::Place::Shelf(ZoneShelf {
                house,
                at: Some(at),
            }))
        };
        let what = put.r#ref.clone();
        let puts = |seq| {
            let mut found = between(seq, None, None, (&what, 1));
            found.kind = ZoneDeedKind::Found.into();
            let at = shelf(zone_shelf::At::Put(put.clone()));
            [found, between(seq + 1, None, at, (&what, 1))]
        };
        let gets = |seq| between(seq, shelf(zone_shelf::At::Take(id)), None, (&what, 1));
        let ((mut ann, _), (mut bob, mut his)) = (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        bob.refused(&mut his);
        let had = bob.has("", &what);
        for who in [&mut ann, &mut bob] {
            assert!(puts(1).into_iter().all(|d| who.reaches(foot, d)));
        }
        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [2]);
        assert_eq!(bob.has("", &what), had + 1);
        // What she put there is there for one of the two.
        assert!(bob.reaches(foot, gets(3)));
        assert!(ann.reaches(foot, gets(3)));
        new.write().await.unwrap();
        old.write().await.unwrap();
        assert_eq!((bob.has("", &what), ann.has("", &what)), (had + 2, had));
        assert!(saves.shelves().unwrap().is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn one_who_is_played_elsewhere_leaves_the_shelf_as_it_was() {
        let (path, saves, old, new) = two("leaves").await;
        let ((mut ann, _), (mut bob, _)) = (plays(&old, 0, 1).await, plays(&old, 1, 2).await);
        let (house, id, _, foot) = laid();
        assert!(ann.reaches(foot, lifts(1, None)));
        plays(&new, 0, 3).await;
        old.write().await.unwrap();
        assert_eq!(ann.answer(), Goes::Lost);
        assert!(saves.shelves().unwrap().is_empty());
        assert!(bob.reaches(foot, lifts(1, bag())));
        old.write().await.unwrap();

        // What a guest does is in the file too.
        let ask = kbve_proto::kbve::chuckrpg::v1::ZoneAsk {
            number: 1,
            house,
            ask: Some(kbve_proto::kbve::chuckrpg::v1::zone_ask::Ask::Take(id)),
        };
        assert!(locked(&old.things).ask(foot, now_ms(), &ask).is_none());
        assert!(locked(&new.things).ask(foot, now_ms(), &ask).is_some());
        new.write().await.unwrap();
        assert!(locked(&new.things).asides().is_empty());
        assert_eq!(saves.shelves().unwrap().len(), 1);
        std::fs::remove_file(path).unwrap();
    }

    /// One whose sheet is from before there were bags, with `save`.
    fn before(saves: &Saves, path: &std::path::Path, sheet: &str, save: &str) {
        saves.put("a", 0, 0, Does::Save(save)).unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute("UPDATE character SET sheet = NULL", []).unwrap();
        db.execute("UPDATE character SET sheet = ?1", [sheet])
            .unwrap();
    }

    fn save(told: &str, pack: u32, ally: u32) -> String {
        let of = |n| format!(r#"{{"placed":[{{"item":{{"item_ref":"arrow","count":{n}}}}}]}}"#);
        format!(
            r#"{{{told}"kept":{{"grids":{{"pack":{},"{ALLY}":{}}}}}}}"#,
            of(pack),
            of(ally)
        )
    }

    #[tokio::test]
    async fn the_first_answer_names_every_page_it_knows_and_has_the_sheet_last() {
        let (path, saves, live) = live("names");
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let most = crate::sheet::PAGES as u32;
        for page in 1..=most + 9 {
            let (mut ann, mut own) = plays(&live, 0, page).await;
            assert_eq!(ann.answer(), Goes::On);
            let mut named = Vec::new();
            while let Ok(frame) = own.try_recv() {
                let told = ZoneServerMessage::decode(frame).unwrap().message;
                let Some(zone_server_message::Message::Own(own)) = told else {
                    panic!()
                };
                named.push((own.page, own.sheet.is_some()));
            }
            assert_eq!(named.pop(), Some((page, true)));
            let all: Vec<_> = (page.saturating_sub(most) + 1..page)
                .map(|p| (p, false))
                .collect();
            assert_eq!(named, all);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn bags_are_filled_after_what_is_owed_of_earlier_pages_and_never_again() {
        let (path, saves, live) = live("fills");
        before(&saves, &path, r#"{"have":{"arrow":30}}"#, &save("", 10, 20));
        let (mut ann, _) = plays(&live, 0, 2).await;
        // The page before laid them in the bag, and had no answer.
        let mut lays = between(1, None, None, ("arrow", -20));
        lays.kind = ZoneDeedKind::Laid.into();
        lays.page = 1;
        assert_eq!(ann.does(vec![lays.clone()]), 0);
        assert!(!ann.filled());
        assert_eq!(ann.does(vec![between(1, bag(), None, ("arrow", 5))]), 0);
        assert_eq!((ann.has("", "arrow"), ann.has(ALLY, "arrow")), (15, 15));
        // Nothing is left to be found of what is in the bag.
        assert!(!locked(&ann.held.0.state).sheet.laid.contains_key("arrow"));
        assert_eq!(ann.does(vec![lays]), 0);
        live.write().await.unwrap();

        // Whatever the save says after, it is not asked again.
        saves.put("a", 0, 1, Does::Save(&save("", 10, 20))).unwrap();
        let next = Live::new(saves);
        let (mut ann, _) = plays(&next, 0, 3).await;
        assert_eq!(ann.does(vec![takes(1, None, 1)]), 0);
        assert_eq!((ann.has("", "arrow"), ann.has(ALLY, "arrow")), (15, 15));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_the_save_already_has_in_it_does_not_go_into_the_bag_twice() {
        let (path, saves, live) = live("ahead");
        let told = r#""told":[2,2],"#;
        before(
            &saves,
            &path,
            r#"{"have":{"arrow":30}}"#,
            &save(told, 9, 20),
        );
        let (mut ann, _) = plays(&live, 0, 2).await;
        let puts = between(1, None, bag(), ("arrow", 20));
        let mut shot = between(2, None, None, ("arrow", -1));
        shot.kind = ZoneDeedKind::Used.into();
        assert_eq!(ann.does(vec![puts, shot]), 0);
        assert!(!ann.filled());
        assert_eq!(ann.does(vec![between(3, bag(), None, ("arrow", 1))]), 0);
        assert_eq!((ann.has("", "arrow"), ann.has(ALLY, "arrow")), (10, 19));
        assert!(!locked(&ann.held.0.state).sheet.laid.contains_key("arrow"));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_the_page_of_the_save_did_after_it_goes_into_the_bag() {
        let (path, saves, live) = live("behind");
        let had = r#"{"have":{"arrow":10},"laid":{"arrow":20},"pages":[[1,3]]}"#;
        before(&saves, &path, had, &save(r#""told":[1,3],"#, 10, 20));
        let (mut ann, _) = plays(&live, 0, 2).await;
        let mut puts = between(4, None, bag(), ("arrow", 5));
        puts.page = 1;
        assert_eq!(ann.does(vec![puts]), 0);
        assert!(ann.filled());
        assert_eq!((ann.has("", "arrow"), ann.has(ALLY, "arrow")), (5, 25));
        assert!(!locked(&ann.held.0.state).sheet.laid.contains_key("arrow"));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_save_that_is_ahead_and_does_not_say_so_makes_no_more_of_anything() {
        let (path, saves, live) = live("unsaid");
        before(&saves, &path, r#"{"have":{"arrow":30}}"#, &save("", 10, 20));
        let (mut ann, _) = plays(&live, 0, 2).await;
        let puts = between(1, None, bag(), ("arrow", 20));
        assert_eq!(ann.does(vec![puts]), 0);
        assert_eq!((ann.has("", "arrow"), ann.has(ALLY, "arrow")), (10, 20));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn one_from_before_bags_without_a_save_has_the_first_gear() {
        let (path, saves, live) = live("saveless");
        drop(saves.load("a", 0, "old", 2).unwrap());
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("UPDATE character SET sheet = NULL", []).unwrap();
        let sheet = r#"{"have":{"coin":1},"pages":[[2,0]]}"#;
        db.execute("UPDATE character SET sheet = ?1", [sheet])
            .unwrap();
        let (mut ann, _) = plays(&live, 0, 2).await;
        let gets = between(1, bag(), None, ("iron-sword", 1));
        assert_eq!(ann.does(vec![gets]), 0);
        assert_eq!((ann.coins(), ann.has("", "iron-sword")), (1, 1));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn bags_are_filled_after_a_while_without_a_deed_and_told_of() {
        let (path, saves, live) = live("idle");
        before(&saves, &path, r#"{"have":{"arrow":10}}"#, &save("", 10, 20));
        let (mut ann, mut own) = plays(&live, 0, 2).await;
        ann.refused(&mut own);
        ann.does(Vec::new());
        assert!(!ann.filled());
        ann.heard = Instant::now().checked_sub(BEGINS).unwrap();
        ann.does(Vec::new());
        assert!(ann.filled());
        (0..ANSWERS).for_each(|_| assert_eq!(ann.answer(), Goes::On));
        let told = ZoneServerMessage::decode(own.try_recv().unwrap()).unwrap();
        let Some(zone_server_message::Message::Own(own)) = told.message else {
            panic!()
        };
        assert_eq!(own.sheet.unwrap().bags.len(), 6);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn bags_filled_after_a_deed_that_falls_are_filled_again_as_they_were() {
        let (path, saves, old) = live("refills");
        before(
            &saves,
            &path,
            r#"{"have":{"arrow":10}}"#,
            &save(r#""told":[2,1],"#, 10, 20),
        );
        saves.put("a", 1, 0, Does::Save("{}")).unwrap();
        let new = Live::new(Saves::open(&path).unwrap());
        let ((mut bob, mut his), (mut ann, _)) = (plays(&new, 0, 2).await, plays(&old, 1, 1).await);
        bob.refused(&mut his);
        let [(chest, most), _] = chests();
        ann.does(vec![takes(1, Some(chest), most)]);
        old.write().await.unwrap();
        assert_eq!(bob.does(vec![takes(1, Some(chest), 1)]), 0);
        assert!(!bob.filled());
        assert_eq!(bob.does(vec![between(2, bag(), None, ("arrow", 4))]), 0);
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [1]);
        assert_eq!((bob.has("", "arrow"), bob.has(ALLY, "arrow")), (14, 16));
        assert_eq!(bob.coins(), 0);
        std::fs::remove_file(path).unwrap();
    }

    /// Lays so many of an item, or one worn sword, where they stand.
    pub fn drops(seq: u32, item: &str, count: u32) -> ZoneDeed {
        let to = Some(zone_place::Place::Lying(ZoneLying::default()));
        let mut heap = crate::heaps::tests::told([0.0; 3], &[(item, count)]);
        heap.items[0].item.as_mut().unwrap().wear = 9;
        ZoneDeed {
            kind: ZoneDeedKind::Laid.into(),
            heap: Some(heap),
            ..between(seq, None, to, (item, -(count as i32)))
        }
    }

    /// Takes so many of the first entry of a heap, or of the one that deed of that page laid.
    fn picks(seq: u32, (heap, of): (u64, (u32, u32)), item: &str, count: i32) -> ZoneDeed {
        let lying = ZoneLying {
            heap,
            page: of.0,
            seq: of.1,
            number: 1,
        };
        let from = Some(zone_place::Place::Lying(lying));
        between(seq, from, None, (item, count))
    }

    const HERE: [f32; 3] = [0.0; 3];

    /// The heaps that are to be had, with how much of the first entry.
    fn lie(live: &Live) -> Vec<(u64, u32)> {
        let mut sees = crate::heaps::Sees::new(99, None);
        let heaps = locked(&live.heaps);
        let all = sees.tells(&heaps, &Place::default(), &BTreeSet::new(), true, now_ms());
        all.into_iter()
            .map(|l| (l.id, l.heap.unwrap().items[0].item.as_ref().unwrap().count))
            .collect()
    }

    #[tokio::test]
    async fn what_one_lays_another_takes_once_and_it_is_told_as_it_was() {
        let (path, saves, live, _) = two("ground").await;
        let ((mut ann, mut hers), (mut bob, mut his)) =
            (plays(&live, 0, 1).await, plays(&live, 1, 2).await);
        ann.refused(&mut hers);
        bob.refused(&mut his);
        assert!(ann.reaches(HERE, drops(1, "iron-sword", 1)));
        assert_eq!(ann.has("", "iron-sword"), 0);
        assert!(lie(&live).is_empty(), "nobody else hears of it yet");
        live.write().await.unwrap();
        let [(id, 1)] = lie(&live)[..] else { panic!() };
        let far = [30.0, 0.0, 0.0];
        assert!(!bob.reaches(far, picks(1, (id, (0, 0)), "iron-sword", 1)));
        // By the deed that laid it only who did can name it.
        assert!(!bob.reaches(HERE, picks(2, (0, (1, 1)), "iron-sword", 1)));
        assert!(bob.reaches(HERE, picks(3, (id, (0, 0)), "iron-sword", 1)));
        assert!(!bob.reaches(HERE, picks(4, (id, (0, 0)), "iron-sword", 1)));
        assert!(!ann.reaches(HERE, picks(2, (0, (0, 1)), "iron-sword", 1)));
        assert!(lie(&live).is_empty());
        assert_eq!(bob.refused(&mut his), [1, 2, 4]);
        live.write().await.unwrap();
        let all = saves.all("a").unwrap();
        let sheet = |slot: usize| all[slot].sheet.as_ref().unwrap();
        assert!(!sheet(0).have.contains_key("iron-sword"));
        assert_eq!(
            (sheet(1).have["iron-sword"], sheet(1).taken[0].loose.wear),
            (2, 9)
        );

        // Once a save has it, it need not be told.
        live.saved(&("a".into(), 1), Said::at((2, 2)));
        assert_eq!(locked(&bob.held.0.state).sheet.taken.len(), 1);
        live.saved(&("a".into(), 1), Said::at((2, 3)));
        assert!(locked(&bob.held.0.state).sheet.taken.is_empty());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn of_two_zones_one_gives_what_lies_there_and_what_came_of_it_is_undone() {
        let (path, saves, old, new) = two("grounds").await;
        let ((mut ann, _), (mut bob, mut his)) = (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        bob.refused(&mut his);
        assert!(ann.reaches(HERE, drops(1, "arrow", 5)));
        old.write().await.unwrap();
        assert!(lie(&new).is_empty());
        new.write().await.unwrap();
        let [(id, 5)] = lie(&new)[..] else {
            panic!("the zone after hears of what is laid in the one before")
        };
        let had = bob.has("", "arrow");
        let coins = bob.coins();
        assert!(ann.reaches(HERE, picks(2, (0, (1, 1)), "arrow", 3)));
        assert!(bob.reaches(HERE, picks(1, (id, (0, 0)), "arrow", 5)));
        // He lays down all he has now, which cannot be without them.
        assert!(bob.reaches(HERE, drops(2, "arrow", had + 5)));
        assert!(bob.reaches(HERE, takes(3, None, 1)));
        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [1, 2]);
        assert_eq!((bob.has("", "arrow"), bob.coins()), (had, coins + 1));
        assert_eq!(lie(&new), [(id, 2)]);
        assert!(locked(&bob.held.0.state).shifts.is_empty());
        assert!(bob.reaches(HERE, picks(4, (id, (0, 0)), "arrow", 2)));
        new.write().await.unwrap();
        old.write().await.unwrap();
        assert!(lie(&new).is_empty() && lie(&old).is_empty());
        let all = saves.all("a").unwrap();
        let arrows = |slot: usize| all[slot].sheet.as_ref().unwrap().have["arrow"];
        assert_eq!(arrows(0) + arrows(1), 2 * had);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_sword_taken_twice_and_sold_is_paid_for_once() {
        let (path, saves, old, new) = two("ground-sold").await;
        let ((mut ann, _), (mut bob, mut his)) = (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        bob.refused(&mut his);
        ann.reaches(HERE, drops(1, "iron-sword", 1));
        old.write().await.unwrap();
        new.write().await.unwrap();
        let (id, coins) = (lie(&new)[0].0, bob.coins());
        assert!(ann.reaches(HERE, picks(2, (id, (0, 0)), "iron-sword", 1)));
        assert!(bob.reaches(HERE, picks(1, (id, (0, 0)), "iron-sword", 1)));
        let mut sells = between(2, None, None, ("iron-sword", -2));
        sells.kind = ZoneDeedKind::Sold.into();
        sells.by = "smith".into();
        sells.changes.push(ZoneChange {
            r#ref: "coin".into(),
            by: 160,
        });
        assert!(bob.reaches(HERE, sells));
        assert!(bob.reaches(HERE, drops(3, "coin", coins + 160)));
        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [1, 2, 3]);
        assert_eq!((bob.has("", "iron-sword"), bob.coins()), (1, coins));
        assert!(lie(&new).is_empty());
        assert!(saves.heaps(None).unwrap().unwrap().1.is_empty());
        let state = locked(&bob.held.0.state);
        assert!(state.sheet.taken.is_empty() && state.shifts.is_empty());
        drop(state);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_heap_laid_after_a_take_that_falls_is_the_same_one_after() {
        let (path, _, old, new) = two("ground-again").await;
        let ((mut ann, _), (mut bob, mut his)) = (plays(&old, 0, 1).await, plays(&new, 1, 2).await);
        ann.reaches(HERE, drops(1, "arrow", 5));
        old.write().await.unwrap();
        new.write().await.unwrap();
        let id = lie(&new)[0].0;
        bob.refused(&mut his);
        ann.reaches(HERE, picks(2, (id, (0, 0)), "arrow", 5));
        assert!(bob.reaches(HERE, picks(1, (id, (0, 0)), "arrow", 5)));
        assert!(bob.reaches(HERE, drops(2, "arrow", 4)));
        let known = |new: &Live| {
            let named = BTreeSet::from([Which::Laid(2, 2)]);
            let mut sees = crate::heaps::Sees::new(9, Some(("a".into(), 1)));
            let heaps = locked(&new.heaps);
            sees.tells(&heaps, &Place::default(), &named, false, now_ms())[0].id
        };
        let laid = known(&new);
        assert!(laid > 0);
        old.write().await.unwrap();
        new.write().await.unwrap();
        assert_eq!(bob.refused(&mut his), [1]);
        assert_eq!(known(&new), laid);
        // The page took it by its name meanwhile.
        assert!(bob.reaches(HERE, picks(3, (laid, (0, 0)), "arrow", 4)));
        new.write().await.unwrap();
        assert_eq!(locked(&bob.held.0.state).undo.as_ref().map(|_| ()), None);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn a_heap_lies_there_after_a_restart_and_what_is_sent_again_lays_no_other() {
        let (path, saves, live) = live("ground-stays");
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let (mut ann, _) = plays(&live, 0, 1).await;
        let had = ann.has("", "arrow");
        assert!(ann.reaches(HERE, drops(1, "arrow", 5)));
        live.write().await.unwrap();
        let first = lie(&live);

        let next = Live::new(Saves::open(&path).unwrap());
        assert_eq!(lie(&next), first);
        let (mut ann, _) = plays(&next, 0, 2).await;
        let again = |seq, count| ZoneDeed {
            page: 1,
            ..drops(seq, "arrow", count)
        };
        assert!(ann.reaches(HERE, again(1, 5)));
        assert_eq!(ann.has("", "arrow"), had - 5);
        assert!(ann.reaches(HERE, again(2, 1)));
        next.write().await.unwrap();
        let all = lie(&next);
        assert_eq!(all.len(), 2);
        assert_ne!(all[0].0, all[1].0);
        // By the page that laid it, then by its name.
        assert!(ann.reaches(HERE, picks(1, (0, (1, 1)), "arrow", 2)));
        assert!(
            !ann.reaches(HERE, picks(2, (0, (0, 1)), "arrow", 1)),
            "of this page"
        );
        assert!(ann.reaches(HERE, picks(3, (first[0].0, (0, 0)), "arrow", 3)));
        assert!(!ann.reaches(HERE, picks(4, (0, (1, 1)), "arrow", 1)));
        assert_eq!(ann.has("", "arrow"), had - 1);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn one_who_is_played_elsewhere_leaves_the_ground_as_it_was() {
        let (path, saves, old, new) = two("ground-leaves").await;
        let ((mut ann, _), (mut bob, _)) = (plays(&old, 0, 1).await, plays(&old, 1, 2).await);
        ann.reaches(HERE, drops(1, "arrow", 5));
        old.write().await.unwrap();
        let id = lie(&old)[0].0;
        assert!(bob.reaches(HERE, picks(1, (id, (0, 0)), "arrow", 5)));
        assert!(bob.reaches(HERE, drops(2, "coin", 7)));
        assert!(lie(&old).is_empty());
        new.take("a", 1, 3).await.unwrap();
        old.write().await.unwrap();
        assert_eq!(bob.answer(), Goes::Lost);
        assert_eq!(lie(&old), [(id, 5)]);
        assert_eq!(saves.heaps(None).unwrap().unwrap().1.len(), 1);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn of_laying_a_heap_and_of_failing_to_take_one_the_player_is_told_before_the_answer() {
        let (path, _, live, _) = two("ground-names").await;
        let (mut ann, mut own) = plays(&live, 0, 1).await;
        ann.refused(&mut own);
        let mut far = drops(2, "arrow", 1);
        far.heap.as_mut().unwrap().at.as_mut().unwrap().x = 500.0;
        assert!(ann.reaches(HERE, drops(1, "arrow", 1)));
        assert!(!ann.reaches(HERE, far));
        assert!(!ann.reaches(HERE, picks(3, (77, (0, 0)), "arrow", 1)));
        assert!(ann.reaches(HERE, picks(4, (0, (0, 1)), "arrow", 1)));
        assert!(ann.reaches(HERE, drops(1, "arrow", 1)), "it is sent again");
        let mut asked = Vec::new();
        while asked.is_empty() {
            let goes = ann.answers(|named, room| {
                assert!(room);
                asked.push(named.clone());
                Some(Bytes::from_static(b"lies"))
            });
            assert_eq!(goes, Goes::On);
        }
        let named = [Which::Heap(77), Which::Laid(1, 1)];
        assert_eq!(asked, [BTreeSet::from(named)]);
        assert_eq!(own.try_recv().unwrap(), &b"lies"[..]);
        assert!(ZoneServerMessage::decode(own.try_recv().unwrap()).is_ok());
        assert!(own.try_recv().is_err());
        std::fs::remove_file(path).unwrap();
    }

    async fn joins(live: &Arc<Live>, account: &str, slot: u8, page: u32) -> Plays {
        let held = live.take(account, slot, page).await.unwrap();
        Plays::new(held, page, mpsc::channel(OWNS).0)
    }

    impl Plays {
        /// Was made so many hours ago.
        pub fn ages(&self, hours: i64) {
            let mut state = locked(&self.held.0.state);
            (state.unborn, state.made_ms) = (false, now_ms() - hours * 3_600_000);
        }

        /// All of the character's own.
        pub fn sheet(&self) -> Sheet {
            locked(&self.held.0.state).sheet.clone()
        }

        /// Has them have so many of something.
        pub fn sets(&self, item: &str, count: u32) {
            let mut state = locked(&self.held.0.state);
            state.sheet.have.insert(item.into(), count);
            state.sheet.have.retain(|_, n| *n > 0);
            state.touch();
        }

        /// Has the skill for the dearest work and the goods of it be too many, for want of the materials alone.
        pub fn overdoes(&self) -> [ZoneDeed; 2] {
            let sheet = &mut locked(&self.held.0.state).sheet;
            let have = sheet.have.clone();
            let deeds = sheet.overdoes(0, now_ms());
            sheet.have = have;
            deeds
        }

        /// Has had all that may be had by now.
        pub fn tires(&self) {
            locked(&self.held.0.state).sheet.tires(now_ms());
        }
    }

    #[tokio::test]
    async fn the_first_gear_of_ever_new_characters_is_found_by_who_gathers_it() {
        let (path, saves, live) = live("ground-kits");
        let lays = |of: &mut Plays| {
            assert!(of.reaches(HERE, drops(1, "coin", 250)));
            let from = |name: &str, mut deed: ZoneDeed| {
                let place = Some(zone_place::Place::Bag(name.into()));
                deed.from = Some(ZonePlace { place });
                deed
            };
            assert!(of.reaches(HERE, from(ALLY, drops(2, "iron-sword", 1))));
        };
        // Never saved, each page finds another there.
        for page in 1..=3 {
            lays(&mut joins(&live, "a", 0, page).await);
            live.write().await.unwrap();
        }
        // Saved, erased and made anew.
        for n in 0..3 {
            saves.put("a", 1, 2 * n, Does::Save("{}")).unwrap();
            let mut of = joins(&live, "a", 1, 9).await;
            live.born("a", 1, None);
            lays(&mut of);
            live.write().await.unwrap();
            saves.put("a", 1, 2 * n + 1, Does::Empty).unwrap();
            live.forget(&live.find(&("a".into(), 1)).unwrap());
        }
        // Along with a guest, on another account.
        let rich = r#"{"kept":{"grids":{"pack":{"placed":[{"item":{"item_ref":"iron-sword","count":1}}]}}}}"#;
        saves.put("c", 0, 0, Does::Adopt(rich)).unwrap();
        let mut of = joins(&live, "c", 0, 1).await;
        assert!(of.reaches(HERE, drops(1, "iron-sword", 1)));
        live.write().await.unwrap();

        let next = Live::new(Saves::open(&path).unwrap());
        let mut bob = joins(&next, "b", 0, 1).await;
        bob.ages(25);
        let all = lie(&next);
        assert_eq!(all.len(), 13);
        let what = |count| if count == 250 { "coin" } else { "iron-sword" };
        let mut seq = 1;
        let spent = |of: &Plays| serde_json::to_value(&locked(&of.held.0.state).sheet).unwrap();
        for &(id, count) in &all[..12] {
            let before = spent(&bob)["drawn"]["worth"].clone();
            assert!(bob.reaches(HERE, picks(seq, (id, (0, 0)), what(count), count as i32)));
            assert_ne!(spent(&bob)["drawn"]["worth"], before);
            seq += 1;
        }
        bob.tires();
        let (id, count) = all[12];
        assert!(!bob.reaches(HERE, picks(seq, (id, (0, 0)), what(count), count as i32)));
        assert_eq!(lie(&next), [(id, count)]);

        // What one of a day lays is had for nothing.
        let mut ann = joins(&next, "a", 2, 1).await;
        ann.ages(25);
        assert!(ann.reaches(HERE, drops(1, "coin", 200)));
        next.write().await.unwrap();
        let old = lie(&next)[1].0;
        assert!(bob.reaches(HERE, picks(seq + 1, (old, (0, 0)), "coin", 200)));
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn what_a_new_character_puts_on_a_shelf_has_to_be_found_as_well() {
        let (path, _, live) = live("shelf-kits");
        let (house, put, id, foot) = crate::things::tests::free();
        let item = put.r#ref.clone();
        let shelf = |at| {
            let house = house.clone();
            Some(zone_place::Place::Shelf(ZoneShelf {
                house,
                at: Some(at),
            }))
        };
        let puts = between(1, None, shelf(zone_shelf::At::Put(put.clone())), (&item, 1));
        let gets = |seq| between(seq, shelf(zone_shelf::At::Take(id)), None, (&item, 1));
        let mut seq = 1;
        let mut bob = joins(&live, "b", 0, 1).await;
        bob.ages(25);
        bob.tires();
        for (slot, hours) in [(0, 23), (1, 25)] {
            let mut ann = joins(&live, "a", slot, 1).await;
            ann.ages(hours);
            locked(&ann.held.0.state).sheet.have.insert(item.clone(), 1);
            assert!(ann.reaches(foot, puts.clone()));
            live.write().await.unwrap();
            assert_eq!(bob.reaches(foot, gets(seq)), hours > 24);
            seq += 1;
            if hours < 24 {
                let mut cat = joins(&live, "c", 0, 1).await;
                assert!(cat.reaches(foot, gets(1)));
            }
            live.write().await.unwrap();
        }
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn deeds_past_the_pace_wait_and_none_is_refused_or_out_of_order() {
        let (path, _, live) = live("ground-pace");
        let mut ann = joins(&live, "a", 0, 1).await;
        let mut all: Vec<_> = (1..=125).map(|seq| drops(seq, "coin", 1)).collect();
        all.push(takes(126, None, 7));
        let afoot = Afoot {
            place: Some(Place::default()),
            ..Afoot::default()
        };
        let mut tally = Tally::default();
        ann.weigh(all, &afoot, &mut tally);
        let ack = |of: &Plays| locked(&of.held.0.state).sheet.ack(1);
        assert!(ann.waits() && (120..125).contains(&ack(&ann)));
        let begun = Instant::now();
        while ann.waits() {
            sleep(Duration::from_millis(50)).await;
            ann.weigh(Vec::new(), &afoot, &mut tally);
            assert!(begun.elapsed() < Duration::from_secs(20));
        }
        assert_eq!((ack(&ann), ann.coins()), (126, 250 - 125 + 7));
        assert_eq!(tally.refused.iter().sum::<u64>(), 0);
        std::fs::remove_file(path).unwrap();
    }
}
