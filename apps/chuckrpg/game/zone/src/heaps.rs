//! What lies on the ground: the heaps players laid there, who reaches them and who is told of them.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use kbve_proto::kbve::chuckrpg::v1::{ZoneHeap, ZoneLies, ZoneLoose, ZoneLying};
use kbve_proto::kbve::common::v1::Vec3F;
use kbve_proto::kbve::item::v1::HeldItem;
use psx_sim::PlayerId;
use psx_sim::zone::GALLOP;
use serde::{Deserialize, Serialize};

use crate::hub::is_ref;
use crate::server::SILENT;
use crate::sheet::{Place, is_item, is_sigil, prints};
use crate::sources::{NO_THING, SPENT};

/// How long a heap lies there.
pub const LIES_MS: i64 = 30 * 60 * 1000;
/// How long one is still known after that, as what was taken of it in time may be written late.
pub const GRACE_MS: i64 = 60_000;
/// What lies there for good, whatever becomes of the rest of its heap, as `STAYS` in src/loot.ts: no second one is to be had.
pub const STAYS: [&str; 2] = ["horse-deed", "outlaws-ring"];
/// Until when a heap lies there that has only such left.
pub const FOREVER: i64 = i64::MAX;
/// How many heaps one character may have lying about, with how many entries in them all, and how many more of arrows alone.
type Most = (usize, usize);
const MOST: Most = (60, 200);
const SHOT: Most = (96, 100);
/// How many one account may lay or take from at once, and how many more each second.
const BURST: f64 = 120.0;
const PACE: f64 = 4.0;
pub const ARROWS: [&str; 2] = ["arrow", "broken-arrow"];
/// How many there may be in all, past which one that may go goes for each that comes, and how many until that is written or where all stay.
const ALL: usize = 20_000;
const FULL: usize = 2 * ALL;
/// How many entries one heap has at the most.
pub const ENTRIES: usize = 32;
const WORN: u32 = 1_000_000;
const TIERS: u32 = 1000;

/// How far off, how much higher or lower, in metres, and whether from an ally of theirs too, whose place is the page's word.
type Span = (f32, f32, bool);
/// From where they are or were a player may take something, or have one who goes with them do so,
/// and lay it: what is thrown rolls, and an arrow is forgotten 45 off.
const TAKES: Span = (6.0, 10.0, false);
const GATHERS: Span = (25.0, 10.0, true);
const LAYS: Span = (16.0, 40.0, true);
const SHOOTS: Span = (80.0, 40.0, true);
/// How long where they were counts, how often it is noted, and how far apart.
const TRAIL_MS: i64 = 60_000;
const NOTED_MS: i64 = 250;
const APART: f32 = 1.0;
/// For how long after they come back what they did without a line may come in, and how long that may have been.
const BACK_MS: i64 = 30_000;
const GONE_MS: i64 = 30_000;

/// How near a heap is told of, in metres, and how often it is looked who is near, in milliseconds.
const SEES: f32 = 60.0;
const LOOKS_MS: i64 = 333;
/// The most heaps and entries told to one player at once, unless they asked.
const FEW: usize = 64;
const FEW_ITEMS: usize = 256;
/// How many changes are known one by one.
const LOG: usize = 4096;

const FAR: &str = "that is out of reach";
const ODD: &str = "that is no heap";

/// Whose a character is, and in which slot.
pub type Key = (String, u8);

fn none(n: &u32) -> bool {
    *n == 0
}

/// So many of one thing, with all that sets it apart from others like it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loose {
    pub item: String,
    pub count: u32,
    #[serde(skip_serializing_if = "none")]
    pub wear: u32,
    #[serde(skip_serializing_if = "none")]
    pub tier: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub print: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sigil: Option<String>,
}

impl Loose {
    /// What a page says of one, if it could be so.
    pub fn read(told: &ZoneLoose) -> Option<Self> {
        let held = told.item.as_ref()?;
        let sound = is_item(&held.item_ref)
            && held.count > 0
            && held.wear <= WORN
            && held.tier <= TIERS
            && (held.of_ref.as_ref()).is_none_or(|of| !of.is_empty() && is_ref(of))
            && told.print.is_none_or(|p| p < prints(&held.item_ref))
            && (told.sigil.is_empty() || is_sigil(&told.sigil));
        sound.then(|| Self {
            item: held.item_ref.clone(),
            count: held.count,
            wear: held.wear,
            tier: held.tier,
            of: held.of_ref.clone(),
            print: told.print,
            sigil: Some(told.sigil.clone()).filter(|s| !s.is_empty()),
        })
    }

    fn stays(&self) -> bool {
        STAYS.contains(&self.item.as_str())
    }

    /// Whether it is as any other of its kind.
    pub fn plain(&self) -> bool {
        let (item, count) = (self.item.clone(), self.count);
        let plain = Self {
            item,
            count,
            ..Self::default()
        };
        *self == plain
    }

    pub fn wire(&self, number: u32) -> ZoneLoose {
        ZoneLoose {
            number,
            item: Some(HeldItem {
                item_ref: self.item.clone(),
                count: self.count,
                wear: self.wear,
                tier: self.tier,
                of_ref: self.of.clone(),
            }),
            print: self.print,
            sigil: self.sigil.clone().unwrap_or_default(),
        }
    }
}

/// Things that lie together, as they are in the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Heap {
    pub id: u64,
    pub whose: Key,
    /// The deed that laid it.
    pub page: u32,
    pub seq: u32,
    pub at: [f32; 3],
    pub below: bool,
    pub until_ms: i64,
    /// Whether whoever laid it was so new that whoever takes of it has to have found it.
    pub young: bool,
    pub items: BTreeMap<u32, Loose>,
}

impl Heap {
    /// Whether it is only of arrows, which are laid by the dozen.
    fn shot(&self) -> bool {
        (self.items.values()).all(|l| ARROWS.contains(&l.item.as_str()))
    }

    /// Whether something in it stays for good. Such a heap makes room for no other.
    fn stays(&self) -> bool {
        self.items.values().any(Loose::stays)
    }
}

/// What a deed did to the ground, still to be written.
#[derive(Clone, Debug, PartialEq)]
pub enum Shift {
    Lays(Arc<Heap>),
    Takes {
        heap: u64,
        number: u32,
        count: u32,
    },
    /// It had to make room: from then on, or at once where nobody is still owed anything of it.
    Goes {
        heap: u64,
        from_ms: Option<i64>,
    },
}

/// How a heap is in the file, None for gone.
pub type Found = (u64, Option<Heap>);

/// A heap as this zone knows it.
#[derive(Debug)]
struct Lies {
    heap: Heap,
    /// What was taken of each entry and is not in the file yet.
    owed: BTreeMap<u32, u32>,
    /// Until it is in the file only whoever laid it knows of it.
    filed: bool,
    goes: bool,
    old: bool,
    /// Who laid it, if they are here, and else 0.
    player: PlayerId,
    rev: u64,
}

impl Lies {
    fn left(&self, number: u32) -> u32 {
        let has = self.heap.items.get(&number).map_or(0, |l| l.count);
        has.saturating_sub(self.owed.get(&number).copied().unwrap_or(0))
    }

    /// How many there are that have not lain there too long.
    fn lasts(&self, number: u32, now_ms: i64) -> u32 {
        let stays = || self.heap.items.get(&number).is_some_and(Loose::stays);
        if self.heap.until_ms > now_ms || stays() {
            self.left(number)
        } else {
            0
        }
    }

    fn seen(&self, whose: Option<&Key>, now_ms: i64) -> bool {
        !self.goes
            && (self.filed || Some(&self.heap.whose) == whose)
            && self.heap.items.keys().any(|&n| self.lasts(n, now_ms) > 0)
    }

    fn wire(&self, now_ms: i64) -> ZoneHeap {
        let [x, y, z] = self.heap.at;
        let items = self.heap.items.iter().filter_map(|(&number, l)| {
            let count = self.lasts(number, now_ms);
            (count > 0).then(|| {
                let left = Loose { count, ..l.clone() };
                left.wire(number)
            })
        });
        ZoneHeap {
            at: Some(Vec3F { x, y, z }),
            below: self.heap.below,
            items: items.collect(),
        }
    }
}

/// How many more an account may lay or take from, by when.
#[derive(Clone, Copy, Debug)]
struct Pace {
    left: f64,
    ms: i64,
}

impl Pace {
    fn at(self, now_ms: i64) -> Self {
        let back = now_ms.saturating_sub(self.ms).max(0) as f64 / 1000.0 * PACE;
        Self {
            left: (self.left + back).min(BURST),
            ms: now_ms,
        }
    }
}

/// All that lies on the ground. The file has the last word.
#[derive(Debug, Default)]
pub struct Heaps {
    paces: BTreeMap<String, Pace>,
    all: BTreeMap<u64, Lies>,
    by: BTreeMap<Key, BTreeSet<u64>>,
    /// Which of the zones that had the file open this is, so that no two give out the same id.
    turn: u32,
    last: u32,
    /// Those that changed last, and how many did in all.
    log: VecDeque<u64>,
    logged: u64,
}

impl Heaps {
    pub fn of(turn: u32, all: Vec<Heap>) -> Self {
        let mut heaps = Self {
            turn,
            ..Self::default()
        };
        heaps.is(all);
        heaps
    }

    fn pace(&self, account: &str, now_ms: i64) -> Pace {
        let full = Pace {
            left: BURST,
            ms: now_ms,
        };
        self.paces.get(account).map_or(full, |p| p.at(now_ms))
    }

    /// Whether one of that account may lay or take something now.
    pub fn may(&self, account: &str, now_ms: i64) -> bool {
        self.pace(account, now_ms).left >= 1.0
    }

    /// They did.
    pub fn did(&mut self, account: &str, now_ms: i64) {
        let Pace { left, ms } = self.pace(account, now_ms);
        let pace = Pace {
            left: (left - 1.0).max(0.0),
            ms,
        };
        self.paces.insert(account.into(), pace);
    }

    /// The oldest in the file that may go, of the account that has most of such.
    fn most(&self) -> Option<u64> {
        let may = |l: &Lies| l.filed && !l.goes && !l.old && !l.heap.stays();
        let mut by: BTreeMap<&str, Vec<(i64, u64)>> = BTreeMap::new();
        for (&id, l) in self.all.iter().filter(|(_, l)| may(l)) {
            let of = by.entry(&l.heap.whose.0).or_default();
            of.push((l.heap.until_ms, id));
        }
        let of = by.into_values().max_by_key(Vec::len)?;
        of.into_iter().min().map(|(_, id)| id)
    }

    /// Whether there is room for one that no other may push out, or for any beside those of `whose`.
    fn holds(&self, whose: &Key, heap: &Heap) -> bool {
        let of = self.by.get(whose).into_iter().flatten();
        let stay = of.map(|id| &self.all[id]).filter(|l| l.heap.stays());
        let (n, has) = stay.fold((1, heap.items.len()), |(n, has), l| {
            (n + 1, has + l.heap.items.len())
        });
        let stays = || self.all.values().filter(|l| l.heap.stays()).count();
        (heap.shot() || (n <= MOST.0 && has <= MOST.1))
            && self.all.len() < FULL
            && !(heap.stays() && self.all.len() >= ALL && stays() >= ALL)
    }

    /// Has one go to make room.
    fn goes(&mut self, id: u64, now_ms: i64) -> Option<Shift> {
        let lies = self.all.get_mut(&id)?;
        lies.goes = true;
        let from_ms = (!lies.owed.is_empty()).then_some(now_ms);
        self.changed(id);
        Some(Shift::Goes { heap: id, from_ms })
    }

    fn logs(&mut self, id: u64) {
        self.logged += 1;
        self.log.push_back(id);
        if self.log.len() > LOG {
            self.log.pop_front();
        }
    }

    fn changed(&mut self, id: u64) {
        self.logs(id);
        if let Some(lies) = self.all.get_mut(&id) {
            lies.rev = self.logged;
        }
    }

    fn puts(&mut self, heap: Heap, player: PlayerId, filed: bool) {
        let id = heap.id;
        self.by.entry(heap.whose.clone()).or_default().insert(id);
        let lies = Lies {
            heap,
            owed: BTreeMap::new(),
            filed,
            goes: false,
            old: false,
            player,
            rev: 0,
        };
        self.all.insert(id, lies);
        self.changed(id);
    }

    fn removes(&mut self, id: u64) {
        let Some(lies) = self.all.remove(&id) else {
            return;
        };
        if let Some(of) = self.by.get_mut(&lies.heap.whose) {
            of.remove(&id);
            if of.is_empty() {
                self.by.remove(&lies.heap.whose);
            }
        }
        self.logs(id);
    }

    /// The one that `whose` laid by that deed.
    fn laid(&self, whose: &Key, page: u32, seq: u32) -> Option<u64> {
        let mut of = self.by.get(whose)?.iter().copied();
        of.find(|id| {
            let heap = &self.all[id].heap;
            (heap.page, heap.seq) == (page, seq)
        })
    }

    /// Which heap one names in a deed of `page`.
    fn named(&self, lying: &ZoneLying, whose: &Key, page: u32) -> Option<u64> {
        if lying.heap > 0 {
            return Some(lying.heap);
        }
        let page = if lying.page == 0 { page } else { lying.page };
        self.laid(whose, page, lying.seq)
    }

    /// Has those that lay there too long be told as gone, and be known no more once nothing can still be owed of them.
    pub fn ages(&mut self, now_ms: i64) {
        self.paces.retain(|_, p| p.at(now_ms).left < BURST);
        let old = |l: &Lies| l.heap.until_ms <= now_ms && !l.old;
        let past: Vec<_> = (self.all.iter())
            .filter(|(_, l)| old(l) || l.heap.until_ms <= now_ms - GRACE_MS)
            .map(|(&id, l)| (id, l.old))
            .collect();
        for (id, was) in past {
            if was {
                self.clears(id);
            } else {
                self.all.get_mut(&id).unwrap().old = true;
                self.changed(id);
            }
        }
    }

    /// Has only what stays be left of one, or nothing.
    fn clears(&mut self, id: u64) {
        let lies = self.all.get_mut(&id).unwrap();
        lies.heap.items.retain(|_, l| l.stays());
        if lies.heap.items.is_empty() {
            return self.removes(id);
        }
        lies.owed.retain(|n, _| lies.heap.items.contains_key(n));
        (lies.heap.until_ms, lies.old) = (FOREVER, false);
        self.changed(id);
    }

    /// These are in the file; `owed` unless they were given back meanwhile.
    pub fn files(&mut self, all: &[Shift], owed: bool) {
        for shift in all {
            match shift {
                Shift::Lays(heap) => {
                    if let Some(lies) = self.all.get_mut(&heap.id) {
                        lies.filed = true;
                        self.logs(heap.id);
                    } else {
                        self.puts(Heap::clone(heap), 0, true);
                    }
                }
                Shift::Takes {
                    heap,
                    number,
                    count,
                } => {
                    let Some(lies) = self.all.get_mut(heap) else {
                        continue;
                    };
                    if let Some(loose) = lies.heap.items.get_mut(number) {
                        loose.count = loose.count.saturating_sub(*count);
                        if loose.count == 0 {
                            lies.heap.items.remove(number);
                        }
                    }
                    if owed {
                        less(&mut lies.owed, *number, *count);
                    } else {
                        self.changed(*heap);
                    }
                    if self.all[heap].heap.items.is_empty() {
                        self.removes(*heap);
                    }
                }
                Shift::Goes {
                    heap,
                    from_ms: Some(ms),
                } => {
                    // Whoever is owed something of it had that before.
                    if let Some(lies) = self.all.get_mut(heap) {
                        lies.heap.until_ms = lies.heap.until_ms.min(*ms);
                        lies.goes = false;
                        self.changed(*heap);
                    }
                }
                Shift::Goes { heap, .. } => self.removes(*heap),
            }
        }
    }

    /// None of these happened.
    pub fn back(&mut self, all: &[Shift]) {
        for shift in all.iter().rev() {
            match shift {
                Shift::Lays(heap) => {
                    if self.all.get(&heap.id).is_some_and(|l| !l.filed) {
                        self.removes(heap.id);
                    }
                }
                Shift::Takes {
                    heap,
                    number,
                    count,
                } => {
                    if let Some(lies) = self.all.get_mut(heap) {
                        less(&mut lies.owed, *number, *count);
                        self.changed(*heap);
                    }
                }
                Shift::Goes { heap, .. } => {
                    if let Some(lies) = self.all.get_mut(heap) {
                        lies.goes = false;
                        self.changed(*heap);
                    }
                }
            }
        }
    }

    /// Has these be as the file has them, but for what is still to be written.
    pub fn corrects(&mut self, all: Vec<Found>) {
        for (id, is) in all {
            match (self.all.get_mut(&id), is) {
                (Some(lies), None) if lies.filed => self.removes(id),
                (_, None) => {}
                (Some(lies), Some(heap)) => {
                    if lies.heap != heap || !lies.filed {
                        (lies.heap, lies.filed, lies.old) = (heap, true, false);
                        self.changed(id);
                    }
                }
                (None, Some(heap)) => self.puts(heap, 0, true),
            }
        }
    }

    /// Whoever that was is gone, and another may be called so.
    pub fn leaves(&mut self, player: PlayerId, whose: &Key) {
        for id in self.by.get(whose).into_iter().flatten() {
            let lies = self.all.get_mut(id).unwrap();
            if lies.player == player {
                lies.player = 0;
            }
        }
    }

    /// Has all be as the file has it, whose every heap these are.
    pub fn is(&mut self, all: Vec<Heap>) {
        let known: BTreeSet<_> = all.iter().map(|h| h.id).collect();
        let filed = self.all.iter().filter(|(_, l)| l.filed);
        let gone: Vec<_> = (filed.map(|(&id, _)| id))
            .filter(|id| !known.contains(id))
            .collect();
        gone.into_iter().for_each(|id| self.removes(id));
        self.corrects(all.into_iter().map(|h| (h.id, Some(h))).collect());
    }

    fn told(&self, id: u64, sees: &Sees, now_ms: i64) -> Option<(ZoneLies, u64)> {
        let lies = self.all.get(&id)?;
        if !lies.seen(sees.whose.as_ref(), now_ms) {
            return None;
        }
        let own = sees.whose.as_ref() == Some(&lies.heap.whose);
        let (player_id, page, seq) = if own {
            (sees.player, lies.heap.page, lies.heap.seq)
        } else {
            (lies.player, 0, 0)
        };
        let told = ZoneLies {
            id,
            heap: Some(lies.wire(now_ms)),
            player_id,
            page,
            seq,
        };
        Some((told, lies.rev))
    }
}

fn less(owed: &mut BTreeMap<u32, u32>, number: u32, by: u32) {
    if let Some(n) = owed.get_mut(&number) {
        *n = n.saturating_sub(by);
        if *n == 0 {
            owed.remove(&number);
        }
    }
}

fn apart(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// Where a player and those who go with them were at a moment, the player first.
#[derive(Clone, Debug)]
struct Step {
    ms: i64,
    below: bool,
    at: Vec<[f32; 3]>,
}

impl Step {
    fn like(&self, other: &Self) -> bool {
        let mut both = self.at.iter().zip(&other.at);
        self.below == other.below
            && self.at.len() == other.at.len()
            && both.all(|(a, b)| apart(a, b) < APART && (a[1] - b[1]).abs() < APART)
    }
}

/// Where a character was of late, by which it is told what they could reach.
#[derive(Debug, Default)]
pub struct Trail {
    now: Option<Step>,
    steps: VecDeque<Step>,
    /// Since when they have not gone anywhere.
    still_ms: i64,
    /// Where they were before their line broke, how far a horse may have had them since, and until when that counts.
    strays: Option<(Place, f32, i64)>,
}

impl Trail {
    pub fn goes(&mut self, now_ms: i64, place: &Place, allies: &[[f32; 3]]) {
        let at = std::iter::once(place.foot).chain(allies.iter().copied());
        let step = Step {
            ms: now_ms,
            below: place.below,
            at: at.collect(),
        };
        let past = |s: &Step| s.ms <= now_ms - TRAIL_MS;
        while self.steps.front().is_some_and(past) {
            self.steps.pop_front();
        }
        match self.steps.back_mut() {
            Some(last) if last.like(&step) => last.ms = now_ms,
            Some(last) if (0..NOTED_MS).contains(&(now_ms - last.ms)) => {}
            _ => {
                self.steps.push_back(step.clone());
                self.still_ms = now_ms;
            }
        }
        self.now = Some(step);
    }

    /// They are back, and were last at `place`, which the zone has known since `since_ms` if not from here.
    pub fn joins(&mut self, place: Option<Place>, since_ms: i64, now_ms: i64) {
        // A line that broke unnoticed looks like standing still, for as long as it takes to be closed.
        let since = self.now.as_ref().map_or(since_ms, |last| {
            self.still_ms.max(last.ms - SILENT.as_millis() as i64)
        });
        let gone = now_ms.saturating_sub(since).clamp(0, GONE_MS);
        let far = GALLOP * gone as f32 / 1000.0;
        self.strays = place.map(|p| (p, far, now_ms + BACK_MS));
    }

    fn near(&self, now_ms: i64, at: &[f32; 3], below: bool, (reach, high, theirs): Span) -> bool {
        let by = |s: &Step| {
            // The player's own place comes first.
            let mut all = s.at.iter().take(if theirs { usize::MAX } else { 1 });
            s.below == below
                && s.ms > now_ms - TRAIL_MS
                && all.any(|a| apart(a, at) <= reach && (a[1] - at[1]).abs() <= high)
        };
        let strays = self.strays.as_ref().is_some_and(|(place, far, until)| {
            now_ms < *until && place.below == below && apart(&place.foot, at) <= far + reach
        });
        at.iter().all(|v| v.is_finite()) && (strays || self.now.iter().chain(&self.steps).any(by))
    }
}

/// By what it is told whether one reaches a heap.
#[derive(Clone, Copy)]
pub enum Reach<'a> {
    By(&'a Trail),
    /// They did when it was first weighed.
    Been,
}

impl Reach<'_> {
    fn near(&self, now_ms: i64, at: &[f32; 3], below: bool, reach: Span) -> bool {
        match self {
            Self::By(trail) => trail.near(now_ms, at, below, reach),
            Self::Been => true,
        }
    }
}

/// The ground, to one character.
pub struct Ground<'a> {
    pub heaps: &'a mut Heaps,
    pub whose: &'a Key,
    /// Whether they are too new for others to have of them what they never found.
    pub young: bool,
    pub player: PlayerId,
    pub reach: Reach<'a>,
    pub shifts: &'a mut Vec<Shift>,
    /// What the heap of this deed is called, if it had a name before, and once it is laid.
    pub id: Option<u64>,
}

/// So many of an entry that are about to be taken.
#[derive(Debug)]
pub struct Lift {
    heap: u64,
    number: u32,
    pub loose: Loose,
    /// Whether it has to be found by whoever takes it.
    pub young: bool,
}

impl Ground<'_> {
    /// What it comes to that a page lays such a heap by the deed `(page, seq)`, all of `gone` and nothing else. Changes nothing.
    pub fn lay(
        &self,
        told: &ZoneHeap,
        (page, seq): (u32, u32),
        gone: &BTreeMap<&str, u64>,
        now_ms: i64,
    ) -> Result<Heap, &'static str> {
        if !(1..=ENTRIES).contains(&told.items.len()) {
            return Err(ODD);
        }
        let mut items = BTreeMap::new();
        let mut all: BTreeMap<&str, u64> = BTreeMap::new();
        for (number, one) in (1..).zip(&told.items) {
            if one.number != number {
                return Err(ODD);
            }
            let loose = Loose::read(one).ok_or(ODD)?;
            let name = one.item.as_ref().map_or("", |i| &i.item_ref);
            *all.entry(name).or_default() += u64::from(loose.count);
            items.insert(number, loose);
        }
        if all != *gone {
            return Err("what is laid is not what is given up");
        }
        let Vec3F { x, y, z } = told.at.ok_or(ODD)?;
        let heap = Heap {
            id: 0,
            whose: self.whose.clone(),
            page,
            seq,
            at: [x, y, z],
            below: told.below,
            until_ms: now_ms.saturating_add(LIES_MS),
            young: self.young,
            items,
        };
        let reach = if heap.shot() { SHOOTS } else { LAYS };
        if !self.reach.near(now_ms, &heap.at, heap.below, reach) {
            return Err(FAR);
        }
        if !self.heaps.holds(self.whose, &heap) {
            return Err("too much lies about");
        }
        Ok(heap)
    }

    pub fn lays(&mut self, mut heap: Heap, now_ms: i64) {
        let heaps = &mut *self.heaps;
        heap.id = self.id.unwrap_or_else(|| {
            heaps.last += 1;
            u64::from(heaps.turn) << 32 | u64::from(heaps.last)
        });
        self.id = Some(heap.id);
        self.shifts.push(Shift::Lays(Arc::new(heap.clone())));
        let (id, shot) = (heap.id, heap.shot());
        heaps.puts(heap, self.player, false);
        let of = heaps.by[self.whose].iter().map(|id| (id, &heaps.all[id]));
        let mut of: Vec<_> = of
            .filter(|(i, l)| **i != id && l.heap.shot() == shot && l.seen(Some(self.whose), now_ms))
            .map(|(&i, l)| ((!l.heap.stays(), l.heap.until_ms), i, l.heap.items.len()))
            .collect();
        // What stays is counted and never goes.
        of.sort_unstable();
        let (most, entries) = if shot { SHOT } else { MOST };
        let mut left = of.len() + 1;
        let mut has = heaps.all[&id].heap.items.len() + of.iter().map(|o| o.2).sum::<usize>();
        for ((goes, _), heap, few) in of {
            if !goes {
                continue;
            }
            if left <= most && has <= entries {
                break;
            }
            (left, has) = (left - 1, has - few);
            self.shifts.extend(heaps.goes(heap, now_ms));
        }
        if heaps.all.len() > ALL
            && let Some(heap) = heaps.most()
        {
            self.shifts.extend(heaps.goes(heap, now_ms));
        }
    }

    /// What it comes to that so many of one thing are taken by a deed of `page`, or gathered into a bag. Changes nothing.
    pub fn lift(
        &self,
        lying: &ZoneLying,
        page: u32,
        wants: &BTreeMap<&str, u64>,
        gathers: bool,
        now_ms: i64,
    ) -> Result<Lift, &'static str> {
        let id = self.heaps.named(lying, self.whose, page).ok_or(SPENT)?;
        let lies = self.heaps.all.get(&id).ok_or(SPENT)?;
        if !lies.seen(Some(self.whose), now_ms) {
            return Err(SPENT);
        }
        let (at, below) = (&lies.heap.at, lies.heap.below);
        let reach = if gathers { GATHERS } else { TAKES };
        if !self.reach.near(now_ms, at, below, reach) {
            return Err(FAR);
        }
        let loose = lies.heap.items.get(&lying.number).ok_or(SPENT)?;
        let mut wants = wants.iter();
        let (Some((item, &count)), None) = (wants.next(), wants.next()) else {
            return Err("that is not what is there");
        };
        if *item != loose.item {
            return Err(NO_THING);
        }
        let left = lies.lasts(lying.number, now_ms);
        let count = u32::try_from(count).ok().filter(|c| *c <= left);
        Ok(Lift {
            young: lies.heap.young,
            heap: id,
            number: lying.number,
            loose: Loose {
                count: count.ok_or(SPENT)?,
                ..loose.clone()
            },
        })
    }

    pub fn lifts(&mut self, lift: Lift) {
        let Lift {
            heap,
            number,
            loose: Loose { count, .. },
            ..
        } = lift;
        if let Some(lies) = self.heaps.all.get_mut(&heap) {
            *lies.owed.entry(number).or_default() += count;
            self.heaps.changed(heap);
        }
        self.shifts.push(Shift::Takes {
            heap,
            number,
            count,
        });
    }
}

/// A heap a player is to be told of whatever they were told before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Which {
    Heap(u64),
    /// One of their own, by the deed that laid it.
    Laid(u32, u32),
}

impl Which {
    /// The one that a deed of `page` is to take from.
    pub fn of(lying: &ZoneLying, page: u32) -> Self {
        match (lying.heap, lying.page) {
            (0, 0) => Self::Laid(page, lying.seq),
            (0, other) => Self::Laid(other, lying.seq),
            (heap, _) => Self::Heap(heap),
        }
    }
}

/// What one player was told of the ground.
#[derive(Debug, Default)]
pub struct Sees {
    whose: Option<Key>,
    player: PlayerId,
    /// How far they are in `Heaps.log`.
    upto: u64,
    /// The heaps they know, as they last were told of them.
    seen: BTreeMap<u64, u64>,
    waits: VecDeque<u64>,
    looks_ms: i64,
}

impl Sees {
    pub fn whose(&self) -> Option<&Key> {
        self.whose.as_ref()
    }

    /// `whose` is None for a guest.
    pub fn new(player: PlayerId, whose: Option<Key>) -> Self {
        Self {
            player,
            whose,
            ..Self::default()
        }
    }

    /// Finds all that is near or was told of and is not as they know it, the nearest first.
    fn looks(&mut self, heaps: &Heaps, at: &Place, now_ms: i64) {
        self.looks_ms = now_ms + LOOKS_MS;
        let whose = self.whose.as_ref();
        let near = (heaps.all.iter())
            .filter(|(id, l)| self.seen.get(id) != Some(&l.rev) && l.heap.below == at.below)
            .map(|(&id, l)| (apart(&l.heap.at, &at.foot), id, l))
            .filter(|(far, _, l)| *far < SEES && l.seen(whose, now_ms));
        let mut near: Vec<_> = near.map(|(far, id, _)| (far, id)).collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let known = |id: &u64, rev: &u64| heaps.all.get(id).is_some_and(|l| l.rev == *rev);
        let other = self.seen.iter().filter(|(id, rev)| !known(id, rev));
        self.waits = (near.into_iter().map(|(_, id)| id))
            .chain(other.map(|(&id, _)| id))
            .collect();
    }

    /// What they are to be told now, those `named` in any case and the rest if there is `room` for it.
    pub fn tells(
        &mut self,
        heaps: &Heaps,
        at: &Place,
        named: &BTreeSet<Which>,
        room: bool,
        now_ms: i64,
    ) -> Vec<ZoneLies> {
        let gone = |id| ZoneLies {
            id,
            ..ZoneLies::default()
        };
        let mut out = Vec::new();
        for one in named {
            let id = match *one {
                Which::Heap(id) => Some(id),
                Which::Laid(page, seq) => {
                    let whose = self.whose.as_ref();
                    let id = whose.and_then(|w| heaps.laid(w, page, seq));
                    let there = id.filter(|id| heaps.told(*id, self, now_ms).is_some());
                    if there.is_none() {
                        out.push(ZoneLies {
                            player_id: self.player,
                            page,
                            seq,
                            ..gone(0)
                        });
                    }
                    there
                }
            };
            let Some(id) = id else { continue };
            if let Some((told, rev)) = heaps.told(id, self, now_ms) {
                self.seen.insert(id, rev);
                out.push(told);
            } else {
                self.seen.remove(&id);
                out.push(gone(id));
            }
        }
        let missed = (heaps.logged - self.upto) as usize;
        if missed > heaps.log.len() || now_ms >= self.looks_ms || now_ms < self.looks_ms - LOOKS_MS
        {
            self.looks(heaps, at, now_ms);
        } else {
            let news = heaps.log.iter().skip(heaps.log.len() - missed);
            self.waits.extend(news);
        }
        self.upto = heaps.logged;
        if !room {
            return out;
        }
        let (mut few, mut items) = (0, 0);
        while few < FEW
            && items < FEW_ITEMS
            && let Some(id) = self.waits.pop_front()
        {
            let knew = self.seen.get(&id).copied();
            let Some((told, rev)) = heaps.told(id, self, now_ms) else {
                if knew.is_some() {
                    self.seen.remove(&id);
                    out.push(gone(id));
                    few += 1;
                }
                continue;
            };
            let heap = &heaps.all[&id].heap;
            let near = heap.below == at.below && apart(&heap.at, &at.foot) < SEES;
            if knew == Some(rev) || (knew.is_none() && !near) {
                continue;
            }
            self.seen.insert(id, rev);
            items += heap.items.len();
            few += 1;
            out.push(told);
        }
        out
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    impl Heaps {
        /// What is left of every entry, by its heap and number.
        pub fn lying(&self) -> Vec<(u64, u32, String, u32)> {
            let there = self.all.iter().filter(|(_, l)| !l.goes);
            there
                .flat_map(|(&id, l)| {
                    let items = l.heap.items.iter();
                    items.map(move |(&n, i)| (id, n, i.item.clone(), l.left(n)))
                })
                .collect()
        }
    }

    /// What a page says it lays: entries of so many of each, numbered from 1.
    pub fn told(at: [f32; 3], items: &[(&str, u32)]) -> ZoneHeap {
        let [x, y, z] = at;
        let items = (1..).zip(items).map(|(number, &(item, count))| {
            let loose = Loose {
                item: item.into(),
                count,
                ..Loose::default()
            };
            loose.wire(number)
        });
        ZoneHeap {
            at: Some(Vec3F { x, y, z }),
            below: false,
            items: items.collect(),
        }
    }

    fn key(name: &str) -> Key {
        (name.into(), 0)
    }

    fn at(x: f32) -> Place {
        Place {
            foot: [x, 0.0, 0.0],
            ..Place::default()
        }
    }

    /// Lays one of so many of an item at `x`, whoever may.
    fn lays(heaps: &mut Heaps, by: &str, seq: u32, x: f32, item: &str, ms: i64) -> Vec<Shift> {
        let mut shifts = Vec::new();
        let mut ground = Ground {
            heaps,
            whose: &key(by),
            young: false,
            player: 7,
            reach: Reach::Been,
            shifts: &mut shifts,
            id: None,
        };
        let gone = [(item, 5)].into();
        let heap = told([x, 0.0, 0.0], &[(item, 2), (item, 3)]);
        let heap = ground.lay(&heap, (1, seq), &gone, ms).unwrap();
        ground.lays(heap, ms);
        shifts
    }

    fn takes(heaps: &mut Heaps, by: &str, heap: u64, count: u64, ms: i64) -> Option<Vec<Shift>> {
        let mut shifts = Vec::new();
        let mut ground = Ground {
            heaps,
            whose: &key(by),
            young: false,
            player: 8,
            reach: Reach::Been,
            shifts: &mut shifts,
            id: None,
        };
        let lying = ZoneLying {
            heap,
            number: 2,
            ..ZoneLying::default()
        };
        let lift = ground.lift(&lying, 1, &[("log", count)].into(), false, ms);
        ground.lifts(lift.ok()?);
        Some(shifts)
    }

    fn hears(sees: &mut Sees, heaps: &Heaps, x: f32, ms: i64) -> Vec<ZoneLies> {
        sees.tells(heaps, &at(x), &BTreeSet::new(), true, ms)
    }

    fn items(told: &ZoneLies) -> Vec<(u32, u32)> {
        let items = told.heap.iter().flat_map(|h| &h.items);
        items
            .map(|l| (l.number, l.item.as_ref().unwrap().count))
            .collect()
    }

    #[test]
    fn one_reaches_as_far_as_they_or_theirs_were_in_the_last_minute() {
        let mut trail = Trail::default();
        let near = |trail: &Trail, ms, x| trail.near(ms, &[x, 0.0, 0.0], false, TAKES);
        assert!(!near(&trail, NOW, 0.0));
        // They ride off, and one who goes with them stays.
        for t in 0..=300 {
            let ms = NOW + t * 100;
            trail.goes(ms, &at(t as f32 * 1.6), &[[-90.0, 0.0, 0.0]]);
        }
        let ends = NOW + 30_000;
        for x in [0.0, 3.0, 240.0, 480.0, 485.0] {
            assert!(near(&trail, ends, x), "{x}");
        }
        assert!(
            !near(&trail, ends, -90.0),
            "where an ally is is the page's word"
        );
        assert!(trail.near(ends, &[-90.0, 0.0, 0.0], false, GATHERS));
        assert!(!near(&trail, ends, 487.0) && !near(&trail, ends, -80.0));
        assert!(!trail.near(ends, &[480.0, 11.0, 0.0], false, TAKES));
        assert!(!trail.near(ends, &[480.0, 0.0, 0.0], true, TAKES));
        for odd in [f32::NAN, f32::INFINITY] {
            assert!(!near(&trail, ends, odd));
        }
        for t in 0..700 {
            trail.goes(ends + t * 100, &at(480.0), &[]);
        }
        let ends = ends + 69_900;
        assert!(near(&trail, ends, 480.0) && !near(&trail, ends, 400.0));
        assert!(trail.steps.len() < 5);
    }

    #[test]
    fn a_line_that_broke_leaves_as_much_way_as_a_horse_goes() {
        let mut trail = Trail::default();
        let near = |trail: &Trail, ms, x| trail.near(ms, &[x, 0.0, 0.0], false, TAKES);
        trail.goes(NOW, &at(0.0), &[]);
        let back = NOW + 5_000;
        trail.joins(Some(at(0.0)), 0, back);
        trail.goes(back, &at(500.0), &[]);
        assert!(near(&trail, back, 80.0) && !near(&trail, back, 90.0));
        assert!(near(&trail, back + BACK_MS - 1, 80.0));
        assert!(!near(&trail, back + BACK_MS, 80.0));
        // They stood still for long, and are back a second after.
        let mut trail = Trail::default();
        for t in 0..=6_000 {
            trail.goes(NOW + t * 100, &at(0.0), &[]);
        }
        let back = NOW + 601_000;
        trail.joins(Some(at(0.0)), 0, back);
        assert!(near(&trail, back, 250.0) && !near(&trail, back, 400.0));
        // From the disk, a day after.
        let mut trail = Trail::default();
        trail.joins(Some(at(0.0)), NOW - 86_400_000, NOW);
        assert!(near(&trail, NOW, 480.0) && !near(&trail, NOW, 500.0));
        let mut trail = Trail::default();
        trail.joins(None, 0, NOW);
        assert!(!near(&trail, NOW, 0.0));
    }

    #[test]
    fn others_hear_of_a_heap_once_it_is_in_the_file_and_not_by_which_deed() {
        let mut heaps = Heaps::of(3, Vec::new());
        let mut ann = Sees::new(1, Some(key("ann")));
        let mut bob = Sees::new(2, Some(key("bob")));
        let mut guest = Sees::new(3, None);
        let laid = lays(&mut heaps, "ann", 4, 0.0, "log", NOW);
        let hers = hears(&mut ann, &heaps, 0.0, NOW);
        let id = 3 << 32 | 1;
        assert_eq!((hers[0].id, hers[0].page, hers[0].seq), (id, 1, 4));
        assert_eq!(
            (hers[0].player_id, items(&hers[0])),
            (1, vec![(1, 2), (2, 3)])
        );
        assert!(hears(&mut bob, &heaps, 0.0, NOW).is_empty());
        assert!(takes(&mut heaps, "bob", id, 1, NOW).is_none());

        heaps.files(&laid, true);
        assert!(
            hears(&mut ann, &heaps, 0.0, NOW + 1).is_empty(),
            "she knows"
        );
        for other in [&mut bob, &mut guest] {
            let told = hears(other, &heaps, 0.0, NOW + 1);
            assert_eq!((told[0].id, told[0].page, told[0].seq), (id, 0, 0));
            assert_eq!(told[0].player_id, 7);
        }
        // What one took is gone for all at once, and there again if they did not.
        let took = takes(&mut heaps, "bob", id, 2, NOW).unwrap();
        assert_eq!(
            items(&hears(&mut ann, &heaps, 0.0, NOW + 2)[0]),
            [(1, 2), (2, 1)]
        );
        assert!(takes(&mut heaps, "ann", id, 2, NOW).is_none());
        heaps.back(&took);
        assert_eq!(
            items(&hears(&mut ann, &heaps, 0.0, NOW + 3)[0]),
            [(1, 2), (2, 3)]
        );
        let took = takes(&mut heaps, "bob", id, 3, NOW).unwrap();
        heaps.files(&took, true);
        assert_eq!(items(&hears(&mut guest, &heaps, 0.0, NOW + 4)[0]), [(1, 2)]);
    }

    #[test]
    fn a_heap_is_told_of_from_near_and_then_wherever_one_goes_until_it_is_gone() {
        let mut heaps = Heaps::default();
        let laid = lays(&mut heaps, "ann", 1, 100.0, "log", NOW);
        heaps.files(&laid, true);
        let mut bob = Sees::new(2, Some(key("bob")));
        assert!(hears(&mut bob, &heaps, 0.0, NOW).is_empty());
        let below = Place {
            below: true,
            ..at(100.0)
        };
        let none = BTreeSet::new();
        assert!(
            bob.tells(&heaps, &below, &none, true, NOW + 1000)
                .is_empty()
        );
        assert!(
            bob.tells(&heaps, &at(100.0), &none, false, NOW + 1500)
                .is_empty(),
            "no room"
        );
        assert_eq!(hears(&mut bob, &heaps, 100.0, NOW + 2000).len(), 1);
        assert!(hears(&mut bob, &heaps, 100.0, NOW + 3000).is_empty());
        let old = NOW + LIES_MS;
        heaps.ages(old - 1);
        assert!(hears(&mut bob, &heaps, 900.0, old - 1).is_empty());
        assert!(takes(&mut heaps, "bob", 1, 1, old - 1).is_some());
        assert!(takes(&mut heaps, "bob", 1, 1, old).is_none());
        heaps.ages(old);
        let told: Vec<_> = (hears(&mut bob, &heaps, 900.0, old).into_iter())
            .map(|t| (t.id, t.heap))
            .collect();
        assert_eq!(told, [(1, None)]);
        assert_eq!(heaps.all.len(), 1);
        heaps.ages(old + GRACE_MS);
        assert!(heaps.all.is_empty() && heaps.by.is_empty());
    }

    #[test]
    fn a_deed_stays_when_the_rest_of_its_heap_has_lain_there_too_long() {
        let mut heaps = Heaps::default();
        let laid = lays(&mut heaps, "ann", 1, 0.0, "log", NOW);
        heaps.files(&laid, true);
        let deed = heaps.all.get_mut(&1).unwrap().heap.items.get_mut(&1);
        *deed.unwrap() = Loose {
            item: STAYS[0].into(),
            count: 1,
            print: Some(2),
            ..Loose::default()
        };
        let (mut ann, mut bob) = (
            Sees::new(1, Some(key("ann"))),
            Sees::new(2, Some(key("bob"))),
        );
        for sees in [&mut ann, &mut bob] {
            let told = hears(sees, &heaps, 0.0, NOW);
            assert_eq!(items(&told[0]), [(1, 1), (2, 3)]);
        }
        let old = NOW + LIES_MS;
        assert!(takes(&mut heaps, "bob", 1, 1, old).is_none(), "a log");
        // Both are told so, and once.
        heaps.ages(old);
        for sees in [&mut ann, &mut bob] {
            let told = hears(sees, &heaps, 0.0, old);
            assert_eq!(items(&told[0]), [(1, 1)]);
        }
        for ms in [old + GRACE_MS, old + GRACE_MS + 1, old + 99 * LIES_MS] {
            heaps.ages(ms);
            let lies = &heaps.all[&1];
            assert_eq!((lies.heap.items.len(), lies.heap.until_ms), (1, FOREVER));
            assert!(lies.seen(Some(&key("bob")), ms));
        }
        let last = heaps.all[&1].heap.items[&1].clone();
        assert_eq!((last.item.as_str(), last.print), (STAYS[0], Some(2)));
    }

    /// Whether one of an item is laid by that deed.
    fn may(heaps: &mut Heaps, by: &str, seq: u32, item: &str, ms: i64) -> bool {
        let mut shifts = Vec::new();
        let mut ground = Ground {
            heaps,
            whose: &key(by),
            young: false,
            player: 7,
            reach: Reach::Been,
            shifts: &mut shifts,
            id: None,
        };
        let heap = told([0.0; 3], &[(item, 1)]);
        let heap = ground.lay(&heap, (1, seq), &[(item, 1)].into(), ms);
        let laid = heap.map(|heap| ground.lays(heap, ms)).is_ok();
        heaps.files(&shifts, true);
        laid
    }

    #[test]
    fn deeds_and_rings_never_make_room_and_no_more_are_laid_than_other_heaps() {
        let mut heaps = Heaps::default();
        let most = MOST.0 as u32;
        assert!(may(&mut heaps, "ann", 1, STAYS[0], NOW));
        for n in 0..2 * most {
            assert!(may(&mut heaps, "ann", 2 + n, "log", NOW + 1));
        }
        assert!(heaps.all.contains_key(&1) && heaps.all.len() == MOST.0);
        // They push out all others, and one more is refused, as is anything else.
        let mut ms = NOW;
        for n in 1..2 * most {
            ms += LIES_MS;
            heaps.ages(ms);
            let laid = may(&mut heaps, "ann", 900 + n, STAYS[(n % 2) as usize], ms);
            assert_eq!(laid, n < most);
        }
        assert_eq!(
            heaps.all.values().filter(|l| l.heap.stays()).count(),
            MOST.0
        );
        assert!(!may(&mut heaps, "ann", 2000, "log", ms));
        assert!(may(&mut heaps, "ann", 2001, "arrow", ms) && may(&mut heaps, "bob", 1, "log", ms));
        // One is taken up, and there is room again.
        let taken = Shift::Takes {
            heap: 1,
            number: 1,
            count: 1,
        };
        heaps.files(&[taken], false);
        assert!(may(&mut heaps, "ann", 2002, STAYS[0], ms));
    }

    #[test]
    fn where_all_is_full_deeds_stay_and_the_rest_still_makes_room() {
        // The account with most has nothing but deeds.
        let deeds = ALL as u64 - 10;
        let heap = |n: u64| Heap {
            id: n + 1,
            whose: (if n < deeds { "a" } else { "b" }.into(), (n % 4) as u8),
            page: 1,
            seq: 1,
            at: [0.0; 3],
            below: false,
            until_ms: if n < deeds { NOW - 1 } else { NOW + LIES_MS },
            young: false,
            items: [(
                1,
                Loose {
                    item: if n < deeds { STAYS[0] } else { "log" }.into(),
                    count: 1,
                    ..Loose::default()
                },
            )]
            .into(),
        };
        let mut heaps = Heaps::of(1, (0..ALL as u64).map(heap).collect());
        let stay = |heaps: &Heaps| heaps.all.values().filter(|l| l.heap.stays()).count();
        for n in 0..30 {
            assert!(may(&mut heaps, "ann", 1 + n, "log", NOW));
            assert_eq!((heaps.all.len(), stay(&heaps)), (ALL, deeds as usize));
        }
        for n in 0..12 {
            assert_eq!(may(&mut heaps, "bob", 1 + n, STAYS[1], NOW), n < 10);
        }
        assert_eq!(stay(&heaps), ALL);
        for n in 0..5 {
            assert!(may(&mut heaps, "cid", 1 + n, "log", NOW));
            assert!(heaps.all.len() <= ALL + 1);
        }
    }

    #[test]
    fn the_oldest_makes_room_and_arrows_push_out_nothing_else() {
        let mut heaps = Heaps::default();
        let mut shifts = Vec::new();
        let sword = lays(&mut heaps, "ann", 1, 0.0, "iron-sword", NOW);
        lays(&mut heaps, "bob", 1, 0.0, "log", NOW);
        for n in 0..5_000 {
            let laid = lays(&mut heaps, "ann", 2 + n, 0.0, "arrow", NOW + 1);
            heaps.files(&laid, true);
            shifts.extend(laid);
        }
        assert_eq!(heaps.all.len(), 2 + SHOT.1 / 2);
        assert_eq!(shifts.len(), 10_000 - SHOT.1 / 2);
        assert!(heaps.log.len() <= LOG);
        heaps.files(&sword, true);
        // One of which something is owed goes in its time, and not from under whoever took it.
        let took = takes(&mut heaps, "bob", 1, 1, NOW);
        assert!(took.is_none(), "it is a sword");
        for n in 0..MOST.0 as u32 {
            let laid = lays(&mut heaps, "ann", 90_000 + n, 0.0, "log", NOW + 2);
            assert_eq!(laid.len(), if n + 1 < MOST.0 as u32 { 1 } else { 2 });
        }
        let seen = |heaps: &Heaps, id: u64| heaps.all[&id].seen(Some(&key("ann")), NOW + 2);
        assert!(!seen(&heaps, 1) && heaps.all[&2].filed == seen(&heaps, 2));
        heaps.back(&[Shift::Goes {
            heap: 1,
            from_ms: None,
        }]);
        assert!(seen(&heaps, 1));
    }

    #[test]
    fn one_that_makes_room_is_still_there_for_who_took_of_it_before() {
        let mut heaps = Heaps::default();
        for n in 0..MOST.0 as u32 {
            let laid = lays(&mut heaps, "ann", n + 1, 0.0, "log", NOW);
            heaps.files(&laid, true);
        }
        let took = takes(&mut heaps, "bob", 1, 1, NOW + 1).unwrap();
        let laid = lays(&mut heaps, "ann", 99, 0.0, "log", NOW + 2);
        let goes = Shift::Goes {
            heap: 1,
            from_ms: Some(NOW + 2),
        };
        assert_eq!(laid[1], goes);
        heaps.files(&laid, true);
        assert!(takes(&mut heaps, "bob", 1, 1, NOW + 2).is_none());
        heaps.back(&took);
        assert!(
            takes(&mut heaps, "bob", 1, 1, NOW + 1).is_some(),
            "weighed again"
        );
    }

    #[test]
    fn one_player_is_told_of_only_so_much_at_once_the_nearest_first() {
        let mut heaps = Heaps::default();
        for n in 0..3 * FEW as u32 {
            let by = format!("p{}", n % 9);
            let laid = lays(&mut heaps, &by, n + 1, n as f32 / 4.0, "log", NOW);
            heaps.files(&laid, true);
        }
        let mut bob = Sees::new(2, None);
        let first = hears(&mut bob, &heaps, 0.0, NOW);
        assert_eq!(first.len(), FEW);
        assert!(first.iter().all(|l| l.id <= FEW as u64));
        let mut all = first.len();
        for t in 1..9 {
            all += hears(&mut bob, &heaps, 0.0, NOW + t * 33).len();
        }
        assert_eq!(all, 3 * FEW);
        // Of more changes than are known one by one none is missed.
        for id in 1..=3 * FEW as u64 {
            for _ in 0..30 {
                let took = takes(&mut heaps, "x", id, 3, NOW).unwrap();
                heaps.back(&took);
            }
            let took = takes(&mut heaps, "x", id, 3, NOW).unwrap();
            heaps.files(&took, true);
        }
        let mut told = BTreeMap::new();
        for t in 10..14 {
            for lies in hears(&mut bob, &heaps, 900.0, NOW + t * 33) {
                told.insert(lies.id, items(&lies));
            }
        }
        assert_eq!(told.len(), 3 * FEW);
        assert!(told.values().all(|i| *i == [(1, 2)]));
    }

    #[test]
    fn who_names_a_heap_is_told_how_it_is_or_that_it_is_gone() {
        let mut heaps = Heaps::default();
        lays(&mut heaps, "ann", 1, 0.0, "log", NOW);
        let named = [
            Which::Heap(1),
            Which::Heap(9),
            Which::Laid(1, 1),
            Which::Laid(1, 5),
        ];
        let named = BTreeSet::from(named);
        let told = |who: &str| -> Vec<_> {
            let mut sees = Sees::new(4, Some(key(who)));
            let told = sees.tells(&heaps, &at(900.0), &named, false, NOW);
            (told.into_iter())
                .map(|t| (t.id, t.page, t.seq, t.heap.is_some()))
                .collect()
        };
        let hers = [
            (1, 1, 1, true),
            (9, 0, 0, false),
            (1, 1, 1, true),
            (0, 1, 5, false),
        ];
        assert_eq!(told("ann"), hers);
        // Another hears nothing of what is not in the file, nor that there is such a thing.
        let his = [
            (1, 0, 0, false),
            (9, 0, 0, false),
            (0, 1, 1, false),
            (0, 1, 5, false),
        ];
        assert_eq!(told("bob"), his);
    }

    #[test]
    fn the_ground_is_put_right_by_the_file_but_for_what_is_owed() {
        let mut heaps = Heaps::default();
        for seq in 1..=3 {
            let laid = lays(&mut heaps, "ann", seq, 0.0, "log", NOW);
            if seq < 3 {
                heaps.files(&laid, true);
            }
        }
        takes(&mut heaps, "bob", 1, 1, NOW).unwrap();
        let mut less = heaps.all[&1].heap.clone();
        less.items.get_mut(&2).unwrap().count = 2;
        let new = Heap {
            id: 9 << 32,
            ..less.clone()
        };
        heaps.is(vec![less, new]);
        let left: Vec<_> = heaps.all.iter().map(|(&id, l)| (id, l.left(2))).collect();
        // The third is not in the file yet.
        assert_eq!(left, [(1, 1), (3, 3), (9 << 32, 2)]);
    }

    #[test]
    fn so_many_entries_and_no_more_lie_about_of_one() {
        let mut heaps = Heaps::default();
        let mut lay = |item: &str, seq| {
            let mut shifts = Vec::new();
            let mut ground = Ground {
                heaps: &mut heaps,
                whose: &key("ann"),
                young: false,
                player: 7,
                reach: Reach::Been,
                shifts: &mut shifts,
                id: None,
            };
            let heap = told([0.0; 3], &[(item, 1); ENTRIES]);
            let gone = [(item, ENTRIES as u64)].into();
            let heap = ground.lay(&heap, (1, seq), &gone, NOW).unwrap();
            ground.lays(heap, NOW);
            shifts.len() - 1
        };
        let logs: Vec<_> = (0..8).map(|n| lay("log", n)).collect();
        assert_eq!(logs, [0, 0, 0, 0, 0, 0, 1, 1]);
        let arrows: Vec<_> = (0..5).map(|n| lay("arrow", 10 + n)).collect();
        assert_eq!(arrows, [0, 0, 0, 1, 1]);
        let seen = |l: &&Lies| l.seen(Some(&key("ann")), NOW);
        assert_eq!(heaps.all.values().filter(seen).count(), 6 + 3);
        assert!(!heaps.all[&1].seen(Some(&key("ann")), NOW));
    }

    #[test]
    fn where_all_is_full_the_oldest_of_who_has_most_goes() {
        let whose = |n: u64| if n < 90 { "a" } else { "b" };
        let heap = |n: u64| Heap {
            id: n + 1,
            whose: (whose(n).into(), (n % 4) as u8),
            page: 1,
            seq: 1,
            at: [0.0; 3],
            below: false,
            until_ms: NOW + LIES_MS - n as i64,
            young: false,
            items: [(1, Loose::default())].into(),
        };
        let mut heaps = Heaps::of(1, (0..ALL as u64).map(heap).collect());
        let one = lays(&mut heaps, "ann", 1, 0.0, "log", NOW);
        let oldest = ALL as u64;
        let goes = |heap| Shift::Goes {
            heap,
            from_ms: None,
        };
        assert_eq!(one[1..], [goes(oldest)]);
        let two = lays(&mut heaps, "ann", 2, 0.0, "log", NOW);
        assert_eq!(two[1..], [goes(oldest - 1)]);
        heaps.files(&one, true);
        heaps.files(&two, true);
        assert_eq!(heaps.all.len(), ALL);
    }

    #[test]
    fn one_account_lays_and_takes_only_so_many_in_a_time() {
        let mut heaps = Heaps::default();
        let does = |heaps: &mut Heaps, by, ms| {
            let may = heaps.may(by, ms);
            may.then(|| heaps.did(by, ms)).is_some()
        };
        let at_once = (0..500).filter(|_| does(&mut heaps, "ann", NOW)).count();
        assert_eq!(at_once, BURST as usize);
        assert!(does(&mut heaps, "bob", NOW));
        // Eight a tick for ten seconds.
        let ticks = (1..=300).flat_map(|t| [t * 1000 / 30; 8]);
        let more = ticks.filter(|ms| does(&mut heaps, "ann", NOW + ms)).count();
        assert!((39..=40).contains(&more), "{more}");
        heaps.ages(NOW + 60_000);
        assert!(heaps.paces.is_empty());
    }
}
