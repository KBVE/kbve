//! Counts what is found once more that was taken up a moment before.

use std::collections::{BTreeMap, HashMap, VecDeque};

use kbve_proto::kbve::chuckrpg::v1::{ZoneDeed, ZoneDeedKind};

use crate::heaps::Key;
use crate::sheet::{Find, PAGES};

/// For how long it is known what was taken up, and how often a character is told of at most.
const HOUR_MS: i64 = 3_600_000;
/// What happens to a thing within this time is one entry, which goes as its first does.
const MINUTE_MS: i64 = 60_000;
/// How many entries one character has at the most. Past that less is counted, and nothing is refused.
const MOST: usize = 8_192;
/// How many characters are watched at once, past which no more are until some are forgotten.
const ALL: usize = 4_096;
/// How long a find waits for the deed that lays it, if it fell.
const FALLS_MS: i64 = 5_000;
/// How much later than the next one a deed may be told of without the clock having been set back.
const LATE_MS: i64 = 5_000;

#[derive(Default)]
pub struct Guard {
    /// The worth of all that was found and not laid before.
    pub worth: u64,
    /// How many of that the same character had taken up in the hour before, and their worth.
    pub again: u64,
    pub again_worth: u64,
    /// From what worth in an hour a character is told of; None for never.
    pub tells: Option<u64>,
    each: HashMap<Key, Watch>,
    /// The time here, which never goes back, and how far it is ahead of the system's clock since that was set back.
    at_ms: i64,
    ahead_ms: i64,
}

#[derive(Default)]
struct Watch {
    given: BTreeMap<String, VecDeque<Given>>,
    /// How many entries `given` has.
    gives: usize,
    /// No number that was ever given out is past it: a thing that is no longer known goes on from here.
    high: u64,
    /// Up to which of a thing each page has found them again, the oldest first.
    counted: Vec<(u32, HashMap<String, u64>)>,
    waits: Option<Waits>,
    /// What was found again since they were last told of, and what all of it is worth.
    since: VecDeque<Minute>,
    worth: u64,
    said_ms: Option<i64>,
    /// How many things were passed over since it was last swept, as there was no room for one more entry.
    missed: u64,
    swept_ms: i64,
    #[cfg(test)]
    walked: usize,
}

/// What was found again within a minute: how many of each thing, and their worth.
struct Minute {
    at_ms: i64,
    things: BTreeMap<String, u64>,
    worth: u64,
}

/// What was taken up within a minute: those after `from`, up to `to`, of all of that thing.
struct Given {
    at_ms: i64,
    from: u64,
    to: u64,
}

/// The last find, which does not count if it is laid under a name at once: then it fell somewhere.
struct Waits {
    page: u32,
    seq: u32,
    at_ms: i64,
    /// Each with up to which of that thing had been taken up before.
    finds: Vec<(Find, u64)>,
}

impl Waits {
    /// Whether that deed lays just what was found.
    fn fell(&self, page: u32, deed: &ZoneDeed) -> bool {
        let next = deed.seq.checked_sub(1).map(|seq| (page, seq));
        let laid = deed.kind() == ZoneDeedKind::Laid && !deed.piles.is_empty();
        if !laid || next != Some((self.page, self.seq)) {
            return false;
        }
        let mut laid: BTreeMap<&str, i64> = BTreeMap::new();
        for c in &deed.changes {
            *laid.entry(&c.r#ref).or_default() -= i64::from(c.by);
        }
        laid.retain(|_, n| *n != 0);
        let same = |(f, _): &(Find, u64)| {
            let all = laid.get(f.item.as_str());
            all.and_then(|&n| u64::try_from(n).ok()) == Some(f.given.saturating_add(f.plain))
        };
        laid.len() == self.finds.len() && self.finds.iter().all(same)
    }
}

/// What is told of one character.
#[derive(Debug, PartialEq)]
pub struct Says {
    pub things: BTreeMap<String, u64>,
    pub worth: u64,
}

const fn recent(at: i64, now: i64) -> bool {
    now - at < HOUR_MS
}

impl Watch {
    fn entries(&self) -> usize {
        let counted = self.counted.iter().map(|(_, all)| all.len());
        let since = self.since.iter().map(|m| m.things.len());
        self.gives + counted.sum::<usize>() + since.sum::<usize>()
    }

    fn walks(&mut self, _entries: usize) {
        #[cfg(test)]
        {
            self.walked += _entries;
        }
    }

    /// Forgets what was taken up of a thing too long ago, and returns how many entries that were.
    fn fades(&mut self, item: &str, now: i64) -> usize {
        let Some(all) = self.given.get_mut(item) else {
            return 0;
        };
        let had = all.len();
        while all.front().is_some_and(|g| !recent(g.at_ms, now)) {
            all.pop_front();
        }
        let gone = had - all.len();
        if all.is_empty() {
            self.given.remove(item);
        }
        self.gives -= gone;
        self.walks(gone + 1);
        gone
    }

    fn lapses(&mut self, now: i64) {
        while let Some(first) = self.since.pop_front_if(|m| !recent(m.at_ms, now)) {
            self.worth -= first.worth;
        }
    }

    /// Forgets all that is too long ago.
    fn sweeps(&mut self, now: i64) {
        self.walks(self.entries());
        self.lapses(now);
        self.given.retain(|_, all| {
            all.retain(|g| recent(g.at_ms, now));
            !all.is_empty()
        });
        self.gives = self.given.values().map(VecDeque::len).sum();
        let given = &self.given;
        self.counted.retain_mut(|(_, all)| {
            all.retain(|item, upto| given.get(item).is_some_and(|g| *upto > g[0].from));
            !all.is_empty()
        });
        self.swept_ms = now;
    }

    /// Up to which of a thing was taken up.
    fn last(&self, item: &str) -> u64 {
        let given = self.given.get(item).and_then(VecDeque::back);
        given.map_or(self.high, |g| g.to)
    }

    fn gains(&mut self, finds: &[(Find, u64)], now: i64) {
        let mut room = MOST.saturating_sub(self.entries());
        for (find, _) in finds.iter().filter(|(f, _)| f.given > 0) {
            room += self.fades(&find.item, now);
            let last = self.given.get_mut(&find.item).and_then(VecDeque::back_mut);
            let to = match last {
                Some(last) if room == 0 || now - last.at_ms < MINUTE_MS => {
                    last.to = last.to.saturating_add(find.given);
                    last.to
                }
                None if room == 0 => {
                    self.missed += 1;
                    continue;
                }
                last => {
                    let from = last.map_or(self.high, |g| g.to);
                    let to = from.saturating_add(find.given);
                    let all = self.given.entry(find.item.clone()).or_default();
                    all.push_back(Given {
                        at_ms: now,
                        from,
                        to,
                    });
                    self.gives += 1;
                    room -= 1;
                    to
                }
            };
            self.high = self.high.max(to);
        }
    }

    /// Has `page` have found again as many as it may have of what it found, of those up to `last`, and returns how many that are.
    fn again(&mut self, page: u32, (find, last): &(Find, u64), now: i64, room: &mut usize) -> u64 {
        *room += self.fades(&find.item, now);
        let Some(given) = self.given.get(&find.item) else {
            return 0;
        };
        let oldest = given[0].from;
        let at = self.counted.iter().position(|(p, _)| *p == page);
        let had = at.and_then(|at| self.counted[at].1.get_mut(&find.item));
        let upto = had.as_deref().map_or(oldest, |&upto| upto.max(oldest));
        let n = find.plain.min(last.saturating_sub(upto));
        if n == 0 {
            return 0;
        }
        if let Some(had) = had {
            *had = upto + n;
            return n;
        }
        if *room == 0 || (at.is_none() && self.counted.len() > PAGES) {
            self.missed += 1;
            return 0;
        }
        *room -= 1;
        let at = at.unwrap_or_else(|| {
            self.counted.push((page, HashMap::new()));
            self.counted.len() - 1
        });
        self.counted[at].1.insert(find.item.clone(), upto + n);
        n
    }

    /// Keeps what was found again, to tell of it.
    fn notes(&mut self, at_ms: i64, find: &Find, n: u64, room: &mut usize) {
        if (self.since.back()).is_none_or(|m| at_ms - m.at_ms >= MINUTE_MS) {
            self.since.push_back(Minute {
                at_ms,
                things: BTreeMap::new(),
                worth: 0,
            });
        }
        let minute = self.since.back_mut().expect("there is one now");
        match minute.things.get_mut(&find.item) {
            Some(has) => *has += n,
            None if *room == 0 => {
                self.missed += 1;
                return;
            }
            None => {
                *room -= 1;
                minute.things.insert(find.item.clone(), n);
            }
        }
        let worth = n.saturating_mul(find.each).min(u64::MAX - self.worth);
        minute.worth += worth;
        self.worth += worth;
    }
}

impl Guard {
    pub fn from_env() -> Self {
        let tells = std::env::var("ZONE_FOUND_AGAIN").ok();
        Self {
            tells: tells.and_then(|n| n.parse().ok()),
            ..Self::default()
        }
    }

    fn clock(&mut self, now: i64) -> i64 {
        if now + self.ahead_ms < self.at_ms - LATE_MS {
            self.ahead_ms = self.at_ms - now;
        }
        self.at_ms = self.at_ms.max(now + self.ahead_ms);
        self.at_ms
    }

    /// A deed was let through; `finds` is what `Sheet::found` had for it, each thing once, and `knows` whether the sheet has a page.
    pub fn hears(
        &mut self,
        key: &Key,
        page: u32,
        deed: &ZoneDeed,
        finds: Vec<Find>,
        knows: impl Fn(u32) -> bool,
        now: i64,
    ) {
        let now = self.clock(now);
        if let Some(watch) = self.each.get_mut(key) {
            if (watch.waits.as_ref()).is_some_and(|was| was.fell(page, deed)) {
                watch.waits = None;
            }
            if watch.counted.len() >= PAGES || watch.entries() >= MOST {
                watch.counted.retain(|(page, _)| knows(*page));
            }
        }
        self.counts(key, now);
        if finds.is_empty() {
            return;
        }
        for find in &finds {
            let worth = find.plain.saturating_mul(find.each);
            self.worth = self.worth.saturating_add(worth);
        }
        if self.each.len() >= ALL && !self.each.contains_key(key) {
            return;
        }
        let watch = self.each.entry(key.clone()).or_default();
        let last = |find: Find| {
            let last = watch.last(&find.item);
            (find, last)
        };
        let finds: Vec<_> = finds.into_iter().map(last).collect();
        watch.gains(&finds, now);
        watch.waits = Some(Waits {
            page,
            seq: deed.seq,
            at_ms: now,
            finds,
        });
    }

    /// Counts the find that waits, and returns what there is to tell of them.
    fn counts(&mut self, key: &Key, now: i64) -> Option<Says> {
        let watch = self.each.get_mut(key)?;
        let was = watch.waits.take()?;
        watch.lapses(now);
        let mut room = MOST.saturating_sub(watch.entries());
        for one in was.finds.iter().filter(|(f, _)| f.plain > 0) {
            let (n, find) = (watch.again(was.page, one, now, &mut room), &one.0);
            if n == 0 {
                continue;
            }
            self.again = self.again.saturating_add(n);
            self.again_worth = (self.again_worth).saturating_add(n.saturating_mul(find.each));
            watch.notes(was.at_ms, find, n, &mut room);
        }
        let worth = watch.worth;
        let said = watch.said_ms.is_some_and(|at| recent(at, now));
        if said || self.tells.is_none_or(|from| worth < from.max(1)) {
            return None;
        }
        watch.said_ms = Some(now);
        watch.worth = 0;
        let mut things = BTreeMap::new();
        for (item, n) in watch.since.drain(..).flat_map(|m| m.things) {
            *things.entry(item).or_default() += n;
        }
        tracing::warn!(account = %key.0, slot = key.1, ?things, worth, "found again what was taken up before");
        Some(Says { things, worth })
    }

    /// Counts finds that nothing came after, and forgets who did nothing for an hour.
    pub fn tends(&mut self, now: i64) {
        let now = self.clock(now);
        let old = |w: &Watch| (w.waits.as_ref()).is_some_and(|f| now - f.at_ms >= FALLS_MS);
        let all: Vec<_> = self.each.iter().filter(|(_, w)| old(w)).collect();
        let all: Vec<Key> = all.into_iter().map(|(key, _)| key.clone()).collect();
        for key in all {
            self.counts(&key, now);
        }
        // Those that are due in the same tick go one after the other.
        let mut few = MOST;
        self.each.retain(|key, w| {
            if few > 0 && now - w.swept_ms >= MINUTE_MS {
                few = few.saturating_sub(w.entries());
                let missed = std::mem::take(&mut w.missed);
                if missed > 0 {
                    tracing::warn!(account = %key.0, slot = key.1, missed, "more is found than is kept count of");
                }
                w.sweeps(now);
            }
            let says = w.said_ms.is_some_and(|at| recent(at, now));
            says || w.waits.is_some() || !(w.given.is_empty() && w.since.is_empty())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ZoneDeedKind::{Found, Laid};
    use kbve_proto::kbve::chuckrpg::v1::{ZoneChange, ZonePile};

    /// One who plays: each deed is of a page, a kind, how many given out of what was laid, and how many not.
    struct Ann {
        guard: Guard,
        now: i64,
        seq: u32,
    }

    impl Ann {
        fn new(tells: Option<u64>) -> Self {
            let guard = Guard {
                tells,
                ..Guard::default()
            };
            let (now, seq) = (1_000_000, 0);
            Self { guard, now, seq }
        }

        fn does(&mut self, page: u32, kind: ZoneDeedKind, item: &str, given: u64, plain: u64) {
            (self.seq, self.now) = (self.seq + 1, self.now + 1000);
            let by = (given + plain) as i32;
            let deed = ZoneDeed {
                seq: self.seq,
                kind: kind.into(),
                changes: vec![ZoneChange {
                    r#ref: item.into(),
                    by: if kind == Laid { -by } else { by },
                }],
                piles: vec![ZonePile::default(); usize::from(kind == Laid)],
                ..ZoneDeed::default()
            };
            let find = Find {
                item: item.into(),
                given,
                plain,
                each: 10,
            };
            let finds = if kind == Found { vec![find] } else { vec![] };
            let key = ("ann".to_owned(), 0);
            (self.guard).hears(&key, page, &deed, finds, |_| true, self.now);
        }

        fn counted(&mut self) -> (u64, u64, u64) {
            self.now += FALLS_MS;
            self.guard.tends(self.now);
            (self.guard.worth, self.guard.again, self.guard.again_worth)
        }
    }

    #[test]
    fn a_find_like_what_was_taken_up_is_counted_for_each_page() {
        let mut ann = Ann::new(None);
        ann.does(7, Found, "bread", 3, 0);
        assert_eq!(ann.counted(), (0, 0, 0));
        for (page, again) in [(8, 3), (9, 6), (10, 9)] {
            ann.does(page, Found, "bread", 0, 3);
            assert_eq!(ann.counted(), (again * 10, again, again * 10));
        }
        ann.now += HOUR_MS;
        ann.does(11, Found, "bread", 0, 3);
        assert_eq!(ann.counted().1, 9, "that is long ago");
        assert_eq!(ann.guard.each.len(), 0);
    }

    #[test]
    fn a_find_is_counted_against_what_was_taken_up_within_the_same_hour() {
        const MINUTE_MS: i64 = HOUR_MS / 60;
        let mut ann = Ann::new(None);
        let from = ann.now;
        for (minute, given, plain, again) in [
            (0, 1, 0, 0),
            (1, 0, 1, 1),
            (2, 0, 1, 1),
            (50, 1, 0, 1),
            (61, 0, 1, 2),
            (62, 0, 1, 2),
        ] {
            ann.now = from + minute * MINUTE_MS;
            ann.does(7, Found, "bread", given, plain);
            assert_eq!(ann.counted().1, again, "minute {minute}");
        }
    }

    #[test]
    fn what_was_taken_up_leaves_in_its_order_though_the_clock_is_set_back() {
        const MINUTE_MS: i64 = HOUR_MS / 60;
        let mut ann = Ann::new(None);
        let from = ann.now;
        for (minute, given, plain, again) in [
            (1, 1, 0, 0),
            (0, 1, 0, 0),
            (2, 0, 1, 1),
            (3, 0, 1, 2),
            (60, 0, 1, 2),
            (61, 1, 0, 2),
            (62, 0, 2, 3),
        ] {
            ann.now = from + minute * MINUTE_MS;
            ann.does(7, Found, "bread", given, plain);
            assert_eq!(ann.counted().1, again, "minute {minute}");
        }
        ann.now -= 24 * HOUR_MS;
        assert_eq!(ann.counted().1, 3);
        ann.now += HOUR_MS;
        ann.counted();
        assert_eq!(ann.guard.each.len(), 0, "no longer than the hour");
    }

    #[test]
    fn time_goes_no_faster_for_deeds_that_are_told_of_late() {
        let mut guard = Guard::default();
        for now in (1_000_000..2_000_000).step_by(100) {
            guard.tends(now);
            assert_eq!(guard.clock(now - 30), now);
        }
    }

    #[test]
    fn no_more_is_kept_than_of_the_last_hour() {
        let mut ann = Ann::new(None);
        for page in 1..=200 {
            ann.now += HOUR_MS / 10;
            ann.does(page, Found, "bread", 1, 0);
            ann.does(page, Found, "bread", 0, 1);
            assert_eq!(ann.counted().1, u64::from(page));
            let watch = ann.guard.each.values().next().unwrap();
            let kept = (watch.given["bread"].len(), watch.counted.len());
            assert!(kept.0 <= 10 && kept.1 <= 10, "{kept:?}");
        }
    }

    #[test]
    fn honest_play_counts_nothing_but_a_find_like_what_was_taken_up() {
        let mut ann = Ann::new(None);
        for _ in 0..5 {
            // A chest far out: its coins fall, are laid at once, and are taken up.
            ann.does(7, Found, "coin", 0, 5);
            ann.does(7, Laid, "coin", 0, 5);
            ann.does(7, Found, "coin", 5, 0);
            ann.does(7, Found, "raw-trout", 0, 1);
        }
        ann.does(7, Found, "bread", 3, 0);
        assert_eq!(ann.counted(), (300, 0, 0));
        ann.does(7, Found, "raw-trout", 2, 0);
        for _ in 0..9 {
            ann.does(7, Found, "raw-trout", 0, 1);
        }
        assert_eq!(ann.counted(), (390, 2, 20));
    }

    #[test]
    fn one_is_told_of_once_an_hour_and_only_from_a_worth_that_was_set() {
        for (tells, says) in [(None, 0), (Some(90), 0), (Some(60), 1), (Some(30), 1)] {
            let mut ann = Ann::new(tells);
            ann.does(7, Found, "bread", 3, 0);
            let key = ("ann".to_owned(), 0);
            let mut all = vec![];
            for page in 8..10 {
                ann.does(page, Found, "bread", 0, 3);
                all.extend(ann.guard.counts(&key, ann.now));
            }
            assert_eq!(all.len(), says, "{tells:?}");
            if let Some(said) = all.first() {
                assert_eq!(said.worth, tells.unwrap());
                assert_eq!(said.things, [("bread".to_owned(), said.worth / 10)].into());
            }
        }
    }

    /// As many as one deed could name of all there are.
    const THINGS: usize = 250;

    /// One who finds all there is at once, one of each that was laid and one that was not, so many times within `ms`.
    fn worst(times: u32, ms: i64, page: impl Fn(u32) -> u32) -> Guard {
        let (mut guard, key) = (Guard::default(), ("ann".to_owned(), 0));
        let finds: Vec<_> = (0..THINGS)
            .map(|n| Find {
                item: format!("thing-{n}"),
                given: 1,
                plain: 1,
                each: 10,
            })
            .collect();
        for n in 1..=times {
            let now = 1_000_000 + i64::from(n) * ms / i64::from(times);
            let deed = ZoneDeed {
                seq: n,
                kind: Found.into(),
                ..ZoneDeed::default()
            };
            let knows = |p| (n.saturating_sub(PAGES as u32 - 1)..=n).any(|n| page(n) == p);
            guard.hears(&key, page(n), &deed, finds.clone(), knows, now);
            guard.tends(now);
            let entries = guard.each[&key].entries();
            assert!(entries <= MOST, "{entries} after {n}");
        }
        guard
    }

    #[test]
    fn a_page_that_finds_all_there_is_for_a_minute_costs_no_more_by_its_end() {
        let pages = PAGES as u32;
        for (what, page) in [
            ("one page", &(|_: u32| 7_u32) as &dyn Fn(u32) -> u32),
            ("as many as are known", &|n: u32| 1 + n % pages),
            ("always another", &|n: u32| n),
        ] {
            let walked = |times| {
                let guard = worst(times, MINUTE_MS * i64::from(times) / 1_200, page);
                guard.each.values().map(|w| w.walked).sum::<usize>()
            };
            let (first, all) = (walked(600), walked(1_200));
            // Each thing once as it is found again and once as it is taken up, and the whole once a minute.
            assert!(all <= 1_200 * 2 * THINGS + 2 * MOST, "{what}: {all}");
            assert!(
                all - first <= 600 * 2 * THINGS + 2 * MOST,
                "{what}: {first}, {all}"
            );
        }
    }

    #[test]
    fn an_hour_of_all_there_is_has_one_entry_a_minute_for_each_thing_and_no_more_than_may_be() {
        let guard = worst(3_600, 2 * HOUR_MS, |_| 7);
        let watch = guard.each.values().next().unwrap();
        assert!(watch.given.values().all(|all| all.len() <= 60));
        assert!(watch.since.len() <= 60);
        let gives = watch.given.values().map(VecDeque::len).sum::<usize>();
        let worth = watch.since.iter().map(|m| m.worth).sum::<u64>();
        assert_eq!((watch.gives, watch.worth), (gives, worth));
        assert!(guard.again > 0);
    }

    #[test]
    fn past_the_most_entries_less_is_counted_and_never_more() {
        let mut ann = Ann::new(None);
        let key = ("ann".to_owned(), 0);
        ann.does(7, Found, "bread", 3, 0);
        let watch = ann.guard.each.get_mut(&key).unwrap();
        watch.counted = vec![(9, (0..MOST).map(|n| (n.to_string(), 1)).collect())];
        for (page, item, given, plain) in
            [(7, "bread", 2, 0), (7, "coin", 2, 0), (8, "bread", 0, 5)]
        {
            ann.does(page, Found, item, given, plain);
        }
        ann.guard.counts(&key, ann.now);
        let watch = &ann.guard.each[&key];
        assert_eq!((watch.given["bread"][0].to, watch.gives), (5, 1));
        assert!(!watch.given.contains_key("coin"));
        assert_eq!((ann.guard.again, watch.missed), (0, 2));
        ann.now += MINUTE_MS;
        ann.counted();
        ann.does(8, Found, "bread", 0, 5);
        assert_eq!(ann.counted().1, 5, "there is room again");
    }

    #[test]
    fn what_is_laid_in_parts_fell_if_it_comes_to_what_was_found() {
        let mut ann = Ann::new(None);
        let key = ("ann".to_owned(), 0);
        ann.does(7, Found, "bread", 3, 0);
        for (lines, again) in [
            (&[("bread", -2), ("bread", -1)][..], 0),
            (&[("bread", -3), ("coin", 1), ("coin", -1)], 0),
            (&[("bread", -1), ("bread", -1)], 3),
        ] {
            ann.does(7, Found, "bread", 0, 3);
            let change = |&(item, by): &(&str, i32)| ZoneChange {
                r#ref: item.into(),
                by,
            };
            let deed = ZoneDeed {
                seq: ann.seq + 1,
                kind: Laid.into(),
                changes: lines.iter().map(change).collect(),
                piles: vec![ZonePile::default()],
                ..ZoneDeed::default()
            };
            (ann.guard).hears(&key, 7, &deed, vec![], |_| true, ann.now);
            assert_eq!(ann.guard.again, again, "{lines:?}");
        }
    }

    #[test]
    fn a_sum_stays_at_the_most_there_can_be() {
        let mut ann = Ann::new(None);
        for _ in 0..4 {
            ann.does(7, Found, "bread", u64::MAX / 2, u64::MAX / 2);
        }
        assert_eq!(ann.counted(), (u64::MAX, u64::MAX, u64::MAX));
        ann.now += HOUR_MS;
        ann.counted();
        assert_eq!(ann.guard.each.len(), 0);
    }

    #[test]
    fn pages_the_sheet_has_forgotten_make_room_for_later_ones() {
        let mut ann = Ann::new(None);
        let key = ("ann".to_owned(), 0);
        ann.does(1, Found, "bread", 1, 0);
        for page in 2..=200 {
            let knows = |p| p + PAGES as u32 > page;
            let find = Find {
                item: "bread".into(),
                given: 0,
                plain: 1,
                each: 10,
            };
            let deed = ZoneDeed {
                seq: 1,
                ..ZoneDeed::default()
            };
            (ann.guard).hears(&key, page, &deed, vec![find], knows, ann.now);
        }
        assert_eq!(ann.counted().1, 199);
        assert!(ann.guard.each[&key].counted.len() <= PAGES + 1);
    }

    #[test]
    fn a_find_is_not_counted_against_what_came_with_it() {
        let mut ann = Ann::new(None);
        ann.does(7, Found, "bread", 1, 1);
        assert_eq!(ann.counted().1, 0);
        ann.does(7, Found, "bread", 0, 2);
        assert_eq!(ann.counted().1, 1);
        ann.does(7, Found, "coin", 2, 0);
        ann.does(7, Found, "coin", 1, 1);
        ann.does(7, Laid, "coin", 1, 1);
        assert_eq!(ann.counted().1, 1, "all of it fell");
    }

    #[test]
    fn the_last_number_a_deed_may_have_has_none_after_it() {
        let mut ann = Ann::new(None);
        ann.does(7, Found, "bread", 1, 0);
        ann.seq = u32::MAX - 1;
        ann.does(7, Found, "bread", 0, 1);
        let key = ("ann".to_owned(), 0);
        let deed = ZoneDeed {
            kind: Laid.into(),
            changes: vec![ZoneChange {
                r#ref: "bread".into(),
                by: -1,
            }],
            piles: vec![ZonePile::default()],
            ..ZoneDeed::default()
        };
        (ann.guard).hears(&key, 7, &deed, vec![], |_| true, ann.now);
        assert_eq!(ann.guard.again, 1);
    }

    #[test]
    fn what_was_found_again_is_told_of_though_what_was_taken_up_ran_out() {
        let mut ann = Ann::new(Some(20));
        let key = ("ann".to_owned(), 0);
        let start = ann.now;
        ann.does(7, Found, "bread", 1, 0);
        ann.now = start + 59 * MINUTE_MS;
        ann.does(7, Found, "bread", 0, 1);
        assert_eq!(ann.counted().1, 1);
        ann.now = start + 60 * MINUTE_MS + 2 * FALLS_MS;
        ann.guard.tends(ann.now);
        ann.now = start + 61 * MINUTE_MS;
        ann.guard.tends(ann.now);
        ann.does(7, Found, "bread", 1, 0);
        ann.does(7, Found, "bread", 0, 1);
        let says = ann.guard.counts(&key, ann.now).map(|s| s.worth);
        assert_eq!(says, Some(20));
    }

    #[test]
    fn what_ran_out_and_pages_that_are_forgotten_make_room_at_once() {
        let mut ann = Ann::new(None);
        let key = ("ann".to_owned(), 0);
        ann.does(7, Found, "bread", 1, 0);
        ann.now += HOUR_MS - 2 * FALLS_MS;
        ann.does(7, Found, "coin", 1, 0);
        ann.counted();
        let fills = |ann: &mut Ann, few: usize| {
            let watch = ann.guard.each.get_mut(&key).unwrap();
            let all = (0..MOST - few).map(|n| (n.to_string(), 1)).collect();
            watch.counted = vec![(9, all)];
            assert_eq!(watch.entries(), MOST);
        };
        fills(&mut ann, 2);
        ann.now += 2 * FALLS_MS;
        ann.does(7, Found, "bread", 1, 0);
        assert_eq!(ann.guard.each[&key].given["bread"].len(), 1);
        fills(&mut ann, 2);
        let deed = ZoneDeed {
            seq: 1,
            ..ZoneDeed::default()
        };
        (ann.guard).hears(&key, 7, &deed, vec![], |page| page == 7, ann.now);
        assert!(ann.guard.each[&key].counted.is_empty());
    }

    #[test]
    fn many_who_are_due_at_once_are_swept_one_after_the_other() {
        let mut guard = Guard::default();
        let find = |n| Find {
            item: format!("thing-{n}"),
            given: 1,
            plain: 0,
            each: 10,
        };
        let deed = ZoneDeed::default();
        for who in 0..ALL + 9 {
            let finds = (0..if who < 8 { MOST } else { 1 }).map(find).collect();
            let key = (who.to_string(), 0);
            guard.hears(&key, 7, &deed, finds, |_| true, 1_000_000);
        }
        assert_eq!(guard.each.len(), ALL);
        let walks = |guard: &Guard| guard.each.values().map(|w| w.walked).sum::<usize>();
        let mut walked = walks(&guard);
        for tick in 0..20 {
            guard.tends(1_000_000 + tick);
            let all = walks(&guard);
            assert!(all - walked <= 2 * MOST, "{tick}: {walked}, {all}");
            walked = all;
        }
        assert!(guard.each.values().all(|w| w.swept_ms > 0));
        guard.tends(1_000_000 + 2 * HOUR_MS);
        for tick in 1..20 {
            guard.tends(1_000_000 + 2 * HOUR_MS + tick);
        }
        assert!(guard.each.is_empty());
    }
}
