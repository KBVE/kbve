//! A thread's memo backed by every thread's: what one thread worked out the
//! next reads rather than works out again. Asked from the frame too, so
//! nothing here waits: a held lock is a miss, and a thread that misses works
//! it out and keeps its own, as before.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::LocalKey;

use once_cell::race::OnceBox;

use crate::estate::{self, Estate, Stamp};
use crate::realm::Realm;

thread_local! {
    static WENT_WITHOUT: Cell<bool> = const { Cell::new(false) };
}

/// Ticks as more of the world is made: a place laid out, a province's roads.
static MADE: AtomicU64 = AtomicU64::new(0);

/// What is being worked out on this thread went without something not made
/// yet -- a place not laid out, a province's roads not worked out -- so it is
/// not the whole answer, and is not kept as one.
pub(crate) fn went_without() {
    WENT_WITHOUT.set(true);
}

/// More of the world is made: what went without it may be whole now.
pub(crate) fn made_more() {
    MADE.fetch_add(1, Ordering::AcqRel);
}

/// How many times more of the world has been made: what was worked out under
/// an older count may have gone without what is made now.
pub(crate) fn made() -> u64 {
    MADE.load(Ordering::Acquire)
}

/// `make` run, and whether it went without anything; an outer question
/// that asked it went without that too.
pub(crate) fn noting<V>(make: impl FnOnce() -> V) -> (V, bool) {
    let outer = WENT_WITHOUT.replace(false);
    let made = make();
    let missed = WENT_WITHOUT.get();
    WENT_WITHOUT.set(outer || missed);
    (made, missed)
}

/// A hash for keys the world makes itself, tiles and the like, which nobody
/// chooses to collide: a multiply and a rotate a word, where the standard
/// hash ran a round of SipHash for every tile a router asked about.
#[derive(Clone, Copy, Default)]
pub struct TileHasher(u64);

impl std::hash::Hasher for TileHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u32(&mut self, word: u32) {
        self.write_u64(u64::from(word));
    }

    fn write_i32(&mut self, word: i32) {
        self.write_u64(u64::from(word as u32));
    }

    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A map keyed by what the world makes, hashed by [`TileHasher`].
pub type TileMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<TileHasher>>;

/// Every thread's memo, thrown away and started again past `most`.
///
/// What went without something not made yet is kept apart, only until more
/// of the world is made: kept as whole, a bridge patch asked before a town
/// was laid out went on without the town's bridges, for every thread, until
/// the estate next changed; not kept at all, every body standing near the
/// town worked the patch out again every frame.
pub struct Shared<K, V> {
    held: Mutex<Option<TileMap<K, V>>>,
    partial: Mutex<Option<TileMap<K, (u64, V)>>>,
    most: usize,
}

impl<K: Hash + Eq + Copy, V: Clone> Shared<K, V> {
    /// Kept for every thread up to `most`, then started again.
    pub const fn new(most: usize) -> Self {
        Shared {
            held: Mutex::new(None),
            partial: Mutex::new(None),
            most,
        }
    }

    fn peek_partial(&self, key: K, made: u64) -> Option<V> {
        let partial = self.partial.try_lock().ok()?;
        partial
            .as_ref()?
            .get(&key)
            .filter(|(when, _)| *when == made)
            .map(|(_, value)| value.clone())
    }

    fn offer_partial(&self, key: K, made: u64, value: V) {
        let Ok(mut partial) = self.partial.try_lock() else {
            return;
        };
        let partial = partial.get_or_insert_with(TileMap::default);
        if partial.len() >= self.most {
            partial.clear();
        }
        partial.insert(key, (made, value));
    }

    fn peek(&self, key: K) -> Option<V> {
        let held = self.held.try_lock().ok()?;
        held.as_ref()?.get(&key).cloned()
    }

    fn offer(&self, key: K, value: V) {
        let Ok(mut held) = self.held.try_lock() else {
            return;
        };
        let held = held.get_or_insert_with(TileMap::default);
        if held.len() >= self.most {
            held.clear();
        }
        held.entry(key).or_insert(value);
    }

    /// `memo`, then every thread's, and only then `make`.
    pub fn recall(
        &self,
        memo: &'static LocalKey<RefCell<TileMap<K, V>>>,
        mine: usize,
        key: K,
        make: impl FnOnce() -> V,
    ) -> V {
        if let Some(known) = memo.with_borrow(|memo| memo.get(&key).cloned()) {
            return known;
        }
        if let Some(value) = self.peek(key) {
            keep(memo, mine, key, value.clone());
            return value;
        }
        // Read before it is made: a place laid out meanwhile leaves this
        // stale at once.
        let made_by = MADE.load(Ordering::Acquire);
        if let Some(value) = self.peek_partial(key, made_by) {
            went_without();
            return value;
        }
        let (value, missed) = noting(make);
        match missed {
            true => self.offer_partial(key, made_by, value.clone()),
            false => {
                self.offer(key, value.clone());
                keep(memo, mine, key, value.clone());
            }
        }
        value
    }

    /// `memo`, then every thread's, and never made: nothing if no thread has
    /// worked it out yet, or another holds the lock.
    pub fn known(
        &self,
        memo: &'static LocalKey<RefCell<TileMap<K, V>>>,
        mine: usize,
        key: K,
    ) -> Option<V> {
        if let Some(known) = memo.with_borrow(|memo| memo.get(&key).cloned()) {
            return Some(known);
        }
        let value = self.peek(key)?;
        keep(memo, mine, key, value.clone());
        Some(value)
    }

    /// [`Shared::known`], or what went without something not made yet while no
    /// more of the world is made: as [`Shared::recall`] answers, never making.
    pub fn known_so_far(
        &self,
        memo: &'static LocalKey<RefCell<TileMap<K, V>>>,
        mine: usize,
        key: K,
    ) -> Option<V> {
        self.known(memo, mine, key).or_else(|| {
            let value = self.peek_partial(key, MADE.load(Ordering::Acquire))?;
            went_without();
            Some(value)
        })
    }

    /// Everything kept forgotten, so a test can ask again from nothing.
    #[cfg(test)]
    pub fn forget(&self) {
        if let Ok(mut held) = self.held.try_lock() {
            *held = None;
        }
    }
}

fn keep<K: Hash + Eq, V>(
    memo: &'static LocalKey<RefCell<TileMap<K, V>>>,
    mine: usize,
    key: K,
    value: V,
) {
    memo.with_borrow_mut(|memo| {
        if memo.len() >= mine {
            memo.clear();
        }
        memo.insert(key, value);
    });
}

/// What was made of the last few changes of the estate, for every thread:
/// a worker reading one of its own is not to throw out the one the tick
/// reads.
pub struct Stamped<V> {
    made: Mutex<Vec<(Stamp, V)>>,
}

/// Changes kept made at once.
const STAMPS_KEPT: usize = 4;

impl<V: Clone> Default for Stamped<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Clone> Stamped<V> {
    /// Nothing made yet.
    pub const fn new() -> Self {
        Stamped {
            made: Mutex::new(Vec::new()),
        }
    }

    /// What `stamp` made, by this thread's `held` slot, then every thread's,
    /// and only then `make`.
    pub fn recall(
        &self,
        held: &'static LocalKey<RefCell<Option<(Stamp, V)>>>,
        stamp: Stamp,
        make: impl FnOnce() -> V,
    ) -> V {
        let mine = held.with_borrow(|held| {
            held.as_ref()
                .filter(|(made, _)| *made == stamp)
                .map(|(_, value)| value.clone())
        });
        if let Some(mine) = mine {
            return mine;
        }
        let shared = self.made.try_lock().ok().and_then(|made| {
            made.iter()
                .find(|(was, _)| *was == stamp)
                .map(|(_, value)| value.clone())
        });
        if let Some(value) = shared {
            held.set(Some((stamp, value.clone())));
            return value;
        }
        let (value, missed) = noting(make);
        if !missed {
            if let Ok(mut made) = self.made.try_lock() {
                made.retain(|(was, _)| *was != stamp);
                made.truncate(STAMPS_KEPT - 1);
                made.insert(0, (stamp, value.clone()));
            }
            held.set(Some((stamp, value.clone())));
        }
        value
    }
}

/// What a thread holds of something made from the estate: the rows', and the
/// newest change's. Read on every stride, so it takes no lock.
pub type Held<T> = (Option<Arc<T>>, Option<(Stamp, Arc<T>)>);

/// Something made from the estate, made once for every thread: it is
/// milliseconds to make, and made once a thread it was made again on each
/// thread a walker's system next ran on. Never waited on: two threads asking
/// at once may both make it, and one asking while another files a change
/// makes its own.
pub struct Kept<T: 'static> {
    held: &'static LocalKey<RefCell<Held<T>>>,
    rows: OnceBox<Arc<T>>,
    changed: Mutex<Vec<(Stamp, Arc<T>)>>,
}

/// Changes of the estate kept made at once: a worker reading one of its own
/// is not to throw out the one the tick reads.
const CHANGES_KEPT: usize = STAMPS_KEPT;

impl<T: Send + Sync + 'static> Kept<T> {
    /// Held on each thread in `held`.
    pub const fn new(held: &'static LocalKey<RefCell<Held<T>>>) -> Self {
        Kept {
            held,
            rows: OnceBox::new(),
            changed: Mutex::new(Vec::new()),
        }
    }

    /// Whether the rows' has been made, by any thread.
    pub fn made(&self) -> bool {
        self.rows.get().is_some()
    }

    /// The rows' made by `rows`, or as the estate stands made from them by
    /// `changed`.
    pub fn get(
        &self,
        rows: impl FnOnce() -> T,
        changed: impl FnOnce(&Arc<T>, &Estate) -> T,
    ) -> Arc<T> {
        let stamp = estate::stamp();
        let held = self.held.with_borrow(|(rows, kept)| match stamp.is_rows() {
            true => rows.clone(),
            false => kept
                .as_ref()
                .filter(|(made, _)| *made == stamp)
                .map(|(_, made)| made.clone()),
        });
        if let Some(held) = held {
            return held;
        }
        let made_rows = self.rows.get_or_init(|| Box::new(Arc::new(rows()))).clone();
        self.held
            .with_borrow_mut(|(rows, _)| *rows = Some(made_rows.clone()));
        if stamp.is_rows() {
            return made_rows;
        }
        let shared = self.changed.try_lock().ok().and_then(|all| {
            all.iter()
                .find(|(made, _)| *made == stamp)
                .map(|(_, made)| made.clone())
        });
        if let Some(made) = shared {
            self.held
                .with_borrow_mut(|(_, kept)| *kept = Some((stamp, made.clone())));
            return made;
        }
        let estate = estate::current();
        let (made, missed) = noting(|| Arc::new(changed(&made_rows, &estate)));
        if !missed {
            if let Ok(mut all) = self.changed.try_lock() {
                all.retain(|(was, _)| *was != stamp);
                all.truncate(CHANGES_KEPT - 1);
                all.insert(0, (stamp, made.clone()));
            }
            self.held
                .with_borrow_mut(|(_, kept)| *kept = Some((stamp, made.clone())));
        }
        made
    }
}

/// One of something for each realm, made the first time each is asked.
pub struct PerRealm<T> {
    slots: [OnceBox<T>; crate::realm::SLOTS],
}

impl<T> PerRealm<T> {
    /// Nothing made.
    pub const fn new() -> Self {
        PerRealm {
            slots: [const { OnceBox::new() }; crate::realm::SLOTS],
        }
    }

    /// `realm`'s, if it has been made.
    pub fn get(&self, realm: Realm) -> Option<&T> {
        self.slots[realm.slot()].get()
    }

    /// `realm`'s, made by `make` if it has not been.
    pub fn get_or_init(&self, realm: Realm, make: impl FnOnce() -> T) -> &T {
        self.slots[realm.slot()].get_or_init(|| Box::new(make()))
    }
}

impl<T> Default for PerRealm<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Tiles to a side of a block of [`Points`].
const POINTS_BLOCK: i32 = 32;

/// Blocks every thread shares of one field, past which a thread keeps what
/// it works out to itself: four kilobytes each, never let go, since a field
/// at a point never changes.
const POINTS_SHARED: usize = 8192;

type Block = Arc<[std::sync::atomic::AtomicU32]>;

/// The blocks a thread has read of one field, and the last of them.
#[derive(Default)]
pub struct LastBlock {
    last: Option<(bevy_math::IVec2, Block)>,
    mine: HashMap<bevy_math::IVec2, Block>,
}

/// Blocks a thread keeps of one field, shared or not, before it starts again.
const POINTS_MINE: usize = 1024;

impl LastBlock {
    /// Nothing kept.
    pub fn new() -> RefCell<Self> {
        RefCell::new(LastBlock::default())
    }
}

/// A field's value at whole points, worked out the first time any thread
/// asks for each and kept a block at a time for every thread. For the fields
/// every tile near water reads many times over through its neighbours: a
/// river's course and the pond level were read dozens of times a corner, and
/// each test, each worker, started from nothing when the memo was a thread's.
/// A slot is filled without a lock; a block is added only if its shard is
/// free, so the frame never waits.
pub struct Points {
    blocks: OnceBox<dashmap::DashMap<bevy_math::IVec2, Block>>,
    count: std::sync::atomic::AtomicUsize,
}

impl Points {
    /// Nothing kept.
    pub const fn new() -> Self {
        Points {
            blocks: OnceBox::new(),
            count: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn block(&self, at: bevy_math::IVec2) -> Block {
        use dashmap::try_result::TryResult;
        let blocks = self
            .blocks
            .get_or_init(|| Box::new(dashmap::DashMap::new()));
        if let TryResult::Present(block) = blocks.try_get(&at) {
            return block.clone();
        }
        let fresh: Block = (0..POINTS_BLOCK * POINTS_BLOCK)
            .map(|_| std::sync::atomic::AtomicU32::new(f32::NAN.to_bits()))
            .collect();
        use std::sync::atomic::Ordering::Relaxed;
        if self.count.load(Relaxed) < POINTS_SHARED
            && let Some(entry) = blocks.try_entry(at)
        {
            if matches!(entry, dashmap::Entry::Vacant(_)) {
                self.count.fetch_add(1, Relaxed);
            }
            return entry.or_insert(fresh).clone();
        }
        fresh
    }
}

impl Default for Points {
    fn default() -> Self {
        Self::new()
    }
}

/// `field` at `at` through `kept`, or worked out and kept. `field` must
/// never be NaN, which marks a point not yet asked.
pub fn at_point(
    kept: &'static Points,
    last: &'static std::thread::LocalKey<RefCell<LastBlock>>,
    at: bevy_math::IVec2,
    field: impl FnOnce() -> f32,
) -> f32 {
    at_point_if(kept, last, at, |known| !known.is_nan(), field)
}

/// [`at_point`], where what is kept answers only if it is `enough`: worked
/// out by `field` and kept over it otherwise. A NaN is never enough.
pub(crate) fn at_point_if(
    kept: &'static Points,
    last: &'static std::thread::LocalKey<RefCell<LastBlock>>,
    at: bevy_math::IVec2,
    enough: impl FnOnce(f32) -> bool,
    field: impl FnOnce() -> f32,
) -> f32 {
    use std::sync::atomic::Ordering::Relaxed;
    let block_at = at.div_euclid(bevy_math::IVec2::splat(POINTS_BLOCK));
    let local = at - block_at * POINTS_BLOCK;
    let slot = (local.y * POINTS_BLOCK + local.x) as usize;
    let block = last.with_borrow_mut(|held| match &held.last {
        Some((at, block)) if *at == block_at => block.clone(),
        _ => {
            let block = match held.mine.get(&block_at) {
                Some(block) => block.clone(),
                None => {
                    if held.mine.len() >= POINTS_MINE {
                        held.mine.clear();
                    }
                    let block = kept.block(block_at);
                    held.mine.insert(block_at, block.clone());
                    block
                }
            };
            held.last = Some((block_at, block.clone()));
            block
        }
    });
    let known = f32::from_bits(block[slot].load(Relaxed));
    if enough(known) {
        return known;
    }
    let value = field();
    block[slot].store(value.to_bits(), Relaxed);
    value
}

/// `at` as a whole point, if it is one.
pub fn whole(at: bevy_math::Vec2) -> Option<bevy_math::IVec2> {
    (at.x.fract() == 0.0 && at.y.fract() == 0.0 && at.abs().max_element() < 1.0e9)
        .then(|| at.as_ivec2())
}
