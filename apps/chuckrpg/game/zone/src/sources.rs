//! What gives things to whoever comes to it: how much each has, and what was had of it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use kbve_proto::kbve::chuckrpg::v1::ZoneSourceKind;
use psx_sim::dungeon::{Block, FADES};
use psx_sim::folk::DAY;
use psx_sim::zone::TICK_HZ;

use crate::heaps::Ground;
use crate::things::{Shelved, Stands, Things};

/// How long after anyone was near what is in the dungeon is as laid out again.
pub const FADES_MS: i64 = FADES as i64 * 1000 / TICK_HZ as i64;
/// How far what the file has of when a source is full may be behind.
const LAG_MS: i64 = 60_000;
/// How far a foe's end by the ticks may be off that by the clock.
const JITTER_MS: i64 = 2_000;
/// The seed of the dungeon that is the same for all, as `SHARED` in src/save.ts.
pub const SHARED: u32 = 0x6b62_7665;
/// How many days after it hung on the board something is paid for.
const PAID_DAYS: u64 = 1800;
const HOUR_MS: f64 = DAY * 1000.0 / 24.0;
/// How much longer than it is of use a payment is known, as the ticks may fall behind the clock.
const LEE_MS: i64 = 86_400_000;
/// The most sources one character may have had something of and not be let have it again.
pub const MOST: usize = 4096;

/// Why something is not had from a source, where that is counted.
pub const NONE: &str = "there is no such source";
pub const NO_BAG: &str = "there is no such bag";
pub const NO_THING: &str = "there is no such thing there";
pub const SPENT: &str = "there is not as much there";
pub const OVER_WORTH: &str = "more is had than could be by now";
pub const OVER_XP: &str = "more is learnt than could be by now";

pub const REASONS: [&str; 4] = ["unknown", "spent", "allowance", "other"];

/// Where in `REASONS` that is.
pub fn reason(why: &str) -> usize {
    match why {
        NONE | NO_BAG | NO_THING => 0,
        SPENT => 1,
        OVER_WORTH | OVER_XP => 2,
        _ => 3,
    }
}

/// The hunting contracts, as `JOBS` in src/contract.ts: those for anyone, and the harder ones.
const JOBS: [&[&str]; 2] = [
    &["chuckrpg-thin-the-pack", "chuckrpg-quiet-bones"],
    &["chuckrpg-the-long-winter", "chuckrpg-empty-the-barrow"],
];

/// What the blows a prop has had go by among what is gone of it, which no item is called.
pub const BLOWS: &str = "*blows";

/// How many there are of each thing; experience goes by `lesson`.
pub type Counts = BTreeMap<String, u32>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Source {
    pub kind: ZoneSourceKind,
    pub id: String,
}

impl Source {
    /// Whether whoever is first has what is in it, and not each player.
    pub fn shared(&self) -> bool {
        matches!(self.kind, ZoneSourceKind::Prop | ZoneSourceKind::Foe)
    }
}

/// By `ZoneSourceKind`, and then by id.
type Held = BTreeMap<i32, BTreeMap<&'static str, Vec<(&'static str, u32)>>>;

static HELD: LazyLock<Held> = LazyLock::new(|| {
    read(include_bytes!("sources.bin")).expect("sources.bin is as bake/rules.mjs writes it")
});

/// Takes `sources.bin` apart, or None if it is not one.
fn read(mut from: &'static [u8]) -> Option<Held> {
    fn few<const N: usize>(from: &mut &'static [u8]) -> Option<[u8; N]> {
        let (first, rest) = from.split_first_chunk::<N>()?;
        *from = rest;
        Some(*first)
    }
    fn text(from: &mut &'static [u8]) -> Option<&'static str> {
        let [long] = few(from)?;
        let (first, rest) = from.split_at_checked(long.into())?;
        *from = rest;
        std::str::from_utf8(first).ok()
    }
    let from = &mut from;
    if few(from)? != *b"PSR1" {
        return None;
    }
    let items = (0..u16::from_le_bytes(few(from)?))
        .map(|_| text(from))
        .collect::<Option<Vec<_>>>()?;
    let mut all = Held::new();
    for _ in 0..u32::from_le_bytes(few(from)?) {
        let [kind] = few(from)?;
        let id = text(from)?;
        let [n] = few(from)?;
        let mut has = Vec::with_capacity(n.into());
        for _ in 0..n {
            let item = *items.get(usize::from(u16::from_le_bytes(few(from)?)))?;
            has.push((item, u16::from_le_bytes(few(from)?).into()));
        }
        let of = all.entry(kind.into()).or_default();
        if of.insert(id, has).is_some() {
            return None;
        }
    }
    from.is_empty().then_some(all)
}

/// What a prop or a foe of the shared dungeon is laid out with.
pub fn held(kind: ZoneSourceKind, id: &str) -> Option<&'static [(&'static str, u32)]> {
    HELD.get(&kind.into())?.get(id).map(Vec::as_slice)
}

/// The name of every prop or foe that is known to hold anything.
pub fn all(kind: ZoneSourceKind) -> impl Iterator<Item = &'static str> {
    let of = HELD.get(&kind.into());
    of.into_iter().flat_map(|of| of.keys().copied())
}

/// What experience in a skill is counted by, which no item is called.
pub fn lesson(skill: &str) -> String {
    format!("+{skill}")
}

/// The contracts that hang on the board on a day, as `posted` in src/contract.ts.
pub fn posted(day: u64) -> [&'static str; 2] {
    JOBS.map(|of| of[(day % of.len() as u64) as usize])
}

/// A number that is written as it would be, so that nothing has two names.
pub fn number<N: std::str::FromStr + ToString>(text: &str) -> Option<N> {
    let n: N = text.parse().ok()?;
    (n.to_string() == text).then_some(n)
}

/// When something is weighed: by the clock, and by the valley's own hours.
#[derive(Clone, Copy, Debug)]
pub struct When {
    pub ms: i64,
    pub hours: f64,
}

impl When {
    /// Whether what hung on the board on `day` is to be paid to one who was made at `made_ms`, 0 for nobody knows,
    /// and if so until when that is to be known.
    pub fn paid(&self, day: u64, made_ms: i64) -> Result<i64, &'static str> {
        let day_of = |hours: f64| (hours / 24.0).floor().max(0.0) as u64;
        let today = day_of(self.hours);
        if day > today {
            return Err("that day is still to come");
        }
        if today - day > PAID_DAYS {
            return Err("that day is too long ago");
        }
        let age = self.ms.saturating_sub(made_ms).max(0) as f64 / HOUR_MS;
        if made_ms > 0 && day < day_of(self.hours - age) {
            return Err("that day was before there was such a character");
        }
        let over = (day + PAID_DAYS + 1) as f64 * 24.0 - self.hours;
        Ok(self.ms + (over * HOUR_MS) as i64 + LEE_MS)
    }
}

/// So many of a thing that a character had from a source, still to be written.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub source: Source,
    pub what: String,
    /// How many went, of a shared source; else all that were had by then.
    pub count: u32,
    pub most: u32,
    pub full_ms: i64,
}

/// What a character had of the sources that are each player's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own(BTreeMap<Source, (Counts, i64)>);

impl Own {
    pub fn had(&mut self, source: Source, what: String, count: u32, full_ms: i64) {
        let one = self.0.entry(source).or_default();
        one.0.insert(what, count);
        one.1 = one.1.max(full_ms);
    }
}

/// What is gone from one of the shared sources.
#[derive(Debug, Default)]
struct Gone {
    /// As far as the file is known to have it, and what is still to be written.
    filed: Counts,
    owed: Counts,
    /// What went to those whose characters the zone does not keep.
    aside: Counts,
    /// How many blows a prop has had.
    blows: u32,
    full_ms: i64,
    filed_ms: i64,
    /// Whether anyone is near, and whether that was since `full_ms` was last written.
    near: bool,
    renews: bool,
}

impl Gone {
    fn count(&self, what: &str) -> u32 {
        [&self.filed, &self.owed, &self.aside]
            .iter()
            .fold(0, |n, c| {
                n.saturating_add(c.get(what).copied().unwrap_or(0))
            })
    }

    fn all(&self) -> Counts {
        let every = [&self.filed, &self.owed, &self.aside];
        let names: BTreeSet<&String> = every.iter().flat_map(|c| c.keys()).collect();
        names
            .into_iter()
            .map(|n| (n.clone(), self.count(n)))
            .collect()
    }
}

fn less(counts: &mut Counts, what: &str, by: u32) {
    if let Some(n) = counts.get_mut(what) {
        *n = n.saturating_sub(by);
        if *n == 0 {
            counts.remove(what);
        }
    }
}

/// What the file is to be told of a source that is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Renewal {
    pub source: Source,
    pub full_ms: i64,
    pub blows: u32,
}

/// How a source is in the file: what is gone, and until when.
pub type Filed = (Source, Counts, i64);

/// What is gone from the shared sources, by all this zone knows. The file has the last word.
#[derive(Debug, Default)]
pub struct Shared {
    all: BTreeMap<Source, Gone>,
    /// The foes others are to be told of, and the props another zone had something of.
    news: BTreeSet<String>,
    props: BTreeSet<String>,
}

impl Shared {
    /// As another zone left them, none to be full any earlier than it would have had them.
    pub fn of(all: Vec<Filed>) -> Self {
        let mut shared = Self::default();
        for one in all {
            let source = one.0.clone();
            shared.corrects(one);
            shared.all.get_mut(&source).unwrap().full_ms += LAG_MS;
        }
        shared
    }

    fn count(&self, source: &Source, what: &str) -> u32 {
        self.all.get(source).map_or(0, |g| g.count(what))
    }

    fn told(&mut self, source: &Source) {
        if source.kind == ZoneSourceKind::Foe {
            self.news.insert(source.id.clone());
        }
    }

    fn takes(&mut self, take: &Take) {
        let gone = self.all.entry(take.source.clone()).or_default();
        *gone.owed.entry(take.what.clone()).or_default() += take.count;
        gone.full_ms = gone.full_ms.max(take.full_ms);
        self.told(&take.source);
    }

    /// A guest has taken something from the dead, which nobody else can have then.
    pub fn aside(&mut self, foe: &str, what: &str, count: u32, now_ms: i64) {
        let has = held(ZoneSourceKind::Foe, foe).unwrap_or_default();
        if !has.iter().any(|(item, _)| *item == what) {
            return;
        }
        let source = Source {
            kind: ZoneSourceKind::Foe,
            id: foe.into(),
        };
        let gone = self.all.entry(source).or_default();
        let had = gone.aside.entry(what.into()).or_default();
        *had = had.saturating_add(count);
        gone.full_ms = gone.full_ms.max(now_ms + FADES_MS);
    }

    /// These are in the file; `owed` unless they were given back meanwhile.
    pub fn files(&mut self, takes: &[Take], owed: bool) {
        for t in takes.iter().filter(|t| t.source.shared()) {
            let gone = self.all.entry(t.source.clone()).or_default();
            if owed {
                less(&mut gone.owed, &t.what, t.count);
            }
            *gone.filed.entry(t.what.clone()).or_default() += t.count;
            gone.filed_ms = gone.filed_ms.max(t.full_ms);
            gone.full_ms = gone.full_ms.max(t.full_ms);
        }
    }

    /// Those who had these have them no more.
    pub fn back(&mut self, takes: &[Take]) {
        for t in takes.iter().filter(|t| t.source.shared()) {
            if let Some(gone) = self.all.get_mut(&t.source) {
                less(&mut gone.owed, &t.what, t.count);
            }
        }
    }

    /// Has one be as the file has it, but for what is still to be written.
    pub fn corrects(&mut self, (source, counts, full_ms): Filed) {
        let gone = self.all.entry(source.clone()).or_default();
        gone.blows = gone.blows.max(counts.get(BLOWS).copied().unwrap_or(0));
        gone.filed = counts;
        gone.filed_ms = full_ms;
        gone.full_ms = gone.full_ms.max(full_ms);
        self.told(&source);
        if source.kind == ZoneSourceKind::Prop {
            self.props.insert(source.id);
        }
    }

    /// Notes how many blows each prop has had that something is gone from.
    pub fn struck(&mut self, blows: impl Fn(&str) -> i32) {
        for (source, gone) in &mut self.all {
            if source.kind == ZoneSourceKind::Prop {
                gone.blows = gone.blows.max(blows(&source.id).max(0).unsigned_abs());
            }
        }
    }

    /// The props another zone had anything of, since last asked: the blows each has had, and for how many ticks yet.
    pub fn broken(&mut self, now_ms: i64) -> Vec<(String, i32, u64)> {
        let kind = ZoneSourceKind::Prop;
        let told = std::mem::take(&mut self.props).into_iter();
        told.filter_map(|id| {
            let source = Source { kind, id };
            let gone = self.all.get(&source)?;
            let left = (gone.full_ms - now_ms).max(0).unsigned_abs();
            let ticks = (left * u64::from(TICK_HZ)).div_ceil(1000);
            Some((source.id, gone.blows as i32, ticks))
        })
        .collect()
    }

    /// Has those nobody was near for long be full again; `rests` is for how many ticks yet a foe is not as laid out.
    /// Gives the foes that are.
    pub fn tends(
        &mut self,
        blocks: &[Block],
        rests: impl Fn(&str) -> Option<u64>,
        now_ms: i64,
    ) -> Vec<String> {
        let mut full = Vec::new();
        self.all.retain(|source, gone| {
            let foe = source.kind == ZoneSourceKind::Foe;
            let until = if let Some(ticks) = foe.then(|| rests(&source.id)).flatten() {
                // It is only forgotten once it says so, which `clears` is for.
                gone.near = true;
                Some(now_ms + ticks as i64 * 1000 / i64::from(TICK_HZ))
            } else {
                let block = Block::of(&source.id);
                gone.near = blocks.iter().any(|b| block.is_none_or(|of| b.near(of)));
                gone.near.then_some(now_ms + FADES_MS)
            };
            if let Some(until) = until.filter(|u| *u > gone.full_ms) {
                gone.full_ms = until;
                gone.renews = true;
            }
            let stays = gone.near || gone.full_ms > now_ms;
            if !stays && foe {
                full.push(source.id.clone());
            }
            stays
        });
        full
    }

    /// A foe is as it was laid out. Returns whether that is so of what it has, which it is not
    /// yet for one that was searched by a deed that came late.
    pub fn clears(&mut self, foe: &str, now_ms: i64) -> bool {
        let source = Source {
            kind: ZoneSourceKind::Foe,
            id: foe.into(),
        };
        let spent = (self.all.get(&source)).is_some_and(|g| g.full_ms > now_ms + JITTER_MS);
        if spent {
            self.told(&source);
        } else {
            self.all.remove(&source);
        }
        !spent
    }

    /// The foes something was taken from since last asked, and all that is gone from each.
    pub fn news(&mut self) -> Vec<(String, Counts)> {
        let told = std::mem::take(&mut self.news).into_iter();
        told.filter_map(|id| {
            let kind = ZoneSourceKind::Foe;
            let gone = self.all.get(&Source {
                kind,
                id: id.clone(),
            })?;
            Some((id, gone.all()))
        })
        .collect()
    }

    /// Those that are full later than the file has it, or have had more blows; all, at the end.
    pub fn renewals(&self, all: bool) -> Vec<Renewal> {
        let late = |g: &Gone| g.renews && (all || !g.near || g.full_ms > g.filed_ms + LAG_MS);
        let struck = |g: &Gone| g.blows > g.filed.get(BLOWS).copied().unwrap_or(0);
        (self.all.iter())
            .filter(|(_, g)| !g.filed.is_empty() && (late(g) || struck(g)))
            .map(|(source, g)| Renewal {
                source: source.clone(),
                full_ms: g.full_ms,
                blows: g.blows,
            })
            .collect()
    }

    pub fn renewed(&mut self, all: &[Renewal]) {
        for r in all {
            if let Some(gone) = self.all.get_mut(&r.source) {
                gone.filed_ms = gone.filed_ms.max(r.full_ms);
                gone.renews = gone.full_ms > r.full_ms;
                if r.blows > 0 {
                    gone.filed.insert(BLOWS.into(), r.blows);
                }
            }
        }
    }
}

/// What a source may give in a deed, at the most, all deeds together.
pub struct Offer {
    pub source: Source,
    pub most: Counts,
    pub full_ms: i64,
}

/// The houses, to one character.
pub struct Shelves<'a> {
    pub things: &'a mut Things,
    /// Who has the character, as the file knows them.
    pub who: &'a str,
    pub stands: Stands,
    pub shelved: &'a mut Vec<Shelved>,
}

/// All that a deed of one character may take from.
pub struct Springs<'a> {
    pub own: &'a mut Own,
    pub shared: &'a mut Shared,
    pub takes: &'a mut Vec<Take>,
    pub shelves: Shelves<'a>,
    pub ground: Ground<'a>,
    pub made_ms: i64,
    pub when: When,
}

impl Springs<'_> {
    /// What it comes to that so many of each are taken, if there are.
    pub fn draws(
        &mut self,
        offer: Offer,
        wants: &BTreeMap<String, u64>,
    ) -> Result<Vec<Take>, &'static str> {
        let Offer {
            source,
            most,
            full_ms,
        } = offer;
        let shared = source.shared();
        if !shared {
            let now = self.when.ms;
            self.own.0.retain(|_, (_, full_ms)| *full_ms > now);
            if !self.own.0.contains_key(&source) && self.own.0.len() >= MOST {
                return Err("they have had of too many places");
            }
        }
        let own = self.own.0.get(&source);
        let full_ms = own.map_or(full_ms, |o| o.1);
        let mut takes = Vec::new();
        for (what, &count) in wants {
            let most = most.get(what).copied().ok_or(NO_THING)?;
            let had = if shared {
                self.shared.count(&source, what)
            } else {
                own.and_then(|o| o.0.get(what)).copied().unwrap_or(0)
            };
            let all = u64::from(had) + count;
            if all > u64::from(most) {
                return Err(SPENT);
            }
            takes.push(Take {
                source: source.clone(),
                what: what.clone(),
                count: if shared { count as u32 } else { all as u32 },
                most,
                full_ms,
            });
        }
        Ok(takes)
    }

    pub fn takes(&mut self, takes: Vec<Take>) {
        for take in &takes {
            if take.source.shared() {
                self.shared.takes(take);
            } else {
                let (source, what) = (take.source.clone(), take.what.clone());
                self.own.had(source, what, take.count, take.full_ms);
            }
        }
        self.takes.extend(takes);
    }

    pub fn shelves(&mut self, shelved: Shelved) {
        let Shelves { things, who, .. } = &mut self.shelves;
        things.owes(who, shelved.clone());
        self.shelves.shelved.push(shelved);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heaps::{Heaps, Key, Reach};

    const NOW: i64 = 1_800_000_000_000;
    const NOBODY: fn(&str) -> Option<u64> = |_| None;

    /// `sources.bin` with one item and one prop, as the bake writes it.
    const BAKED: &[u8] = b"PSR1\x02\0\x04coin\x05arrow\x02\0\0\0\
        \x01\x050,0,3\x02\0\0\x0c\0\x01\0\x04\x01\
        \x02\x050,0,3\x01\x01\0\x07\0";

    #[test]
    fn what_was_baked_is_read_whole_or_not_at_all() {
        let all = read(BAKED).unwrap();
        assert_eq!(all[&1]["0,0,3"], [("coin", 12), ("arrow", 260)]);
        assert_eq!(all[&2]["0,0,3"], [("arrow", 7)]);
        for end in 0..BAKED.len() {
            assert!(read(&BAKED[..end]).is_none(), "{end}");
        }
        assert!(read(b"PSR2\0\0\0\0\0\0").is_none());
        assert!(read(b"PSR1\0\0\0\0\0\0\0").is_none(), "more than there is");
        assert!(read(b"PSR1\0\0\x01\0\0\0\x01\x01a\x01\0\0\x01\0").is_none());
    }

    #[test]
    fn a_number_has_one_name() {
        assert_eq!(number::<u64>("120"), Some(120));
        for odd in [
            "0120",
            "+1",
            " 1",
            "1 ",
            "",
            "-1",
            "1.0",
            "99999999999999999999999",
        ] {
            assert_eq!(number::<u64>(odd), None, "{odd}");
        }
    }

    fn prop(id: &str) -> Source {
        Source {
            kind: ZoneSourceKind::Prop,
            id: id.into(),
        }
    }

    fn foe(id: &str) -> Source {
        Source {
            kind: ZoneSourceKind::Foe,
            id: id.into(),
        }
    }

    fn renewal(full_ms: i64, blows: u32) -> Renewal {
        Renewal {
            source: prop("0,0,3"),
            full_ms,
            blows,
        }
    }

    #[test]
    fn a_prop_is_told_of_with_what_struck_it() {
        let kind = ZoneSourceKind::Prop;
        let id = all(kind)
            .find(|id| held(kind, id).unwrap()[0].1 > 1)
            .unwrap();
        let has = held(kind, id).unwrap();
        let whole: Counts = has.iter().map(|&(w, n)| (w.to_owned(), n)).collect();
        let full = NOW + 60_000;
        let told = |blows: u32, less: u32| {
            let mut gone = whole.clone();
            *gone.get_mut(has[0].0).unwrap() -= less;
            gone.insert(BLOWS.into(), blows);
            let mut shared = Shared::of(vec![(prop(id), gone, full)]);
            let told = shared.broken(NOW);
            assert!(shared.broken(NOW).is_empty());
            told
        };
        let ticks = 120 * u64::from(TICK_HZ);
        assert_eq!(told(3, 0), [(id.to_owned(), 3, ticks)]);
        assert_eq!(told(3, 1), told(3, 0));
        assert_eq!(told(0, 1), [(id.to_owned(), 0, ticks)]);
    }

    #[test]
    fn the_file_is_told_of_blows_once_it_has_what_they_let_out() {
        let mut shared = Shared::default();
        let one = take(prop("0,0,3"), 4, NOW);
        shared.takes(&one);
        shared.struck(|_| 3);
        assert!(shared.renewals(true).is_empty());
        shared.files(&[one], true);
        let renewals = shared.renewals(false);
        assert_eq!(renewals, [renewal(NOW + FADES_MS, 3)]);
        shared.renewed(&renewals);
        shared.struck(|_| 0);
        assert!(shared.renewals(true).is_empty());
    }

    fn take(source: Source, count: u32, ms: i64) -> Take {
        let full_ms = ms + FADES_MS;
        Take {
            source,
            what: "coin".into(),
            count,
            most: 9,
            full_ms,
        }
    }

    #[test]
    fn a_chest_is_full_again_once_nobody_was_near_for_long() {
        let mut shared = Shared::default();
        shared.takes(&take(prop("0,0,3"), 4, NOW));
        let near = [Block(2, -2)];
        let mut at = NOW;
        while at < NOW + 2 * FADES_MS {
            at += 1000;
            shared.tends(&near, NOBODY, at);
        }
        assert_eq!(shared.count(&prop("0,0,3"), "coin"), 4);
        shared.tends(&[Block(3, 0)], NOBODY, at + FADES_MS - 1);
        assert_eq!(shared.count(&prop("0,0,3"), "coin"), 4);
        shared.tends(&[], NOBODY, at + FADES_MS);
        assert_eq!(shared.count(&prop("0,0,3"), "coin"), 0);
    }

    #[test]
    fn the_next_zone_has_one_full_no_earlier_than_this_would() {
        let mut shared = Shared::default();
        let takes = [take(prop("0,0,3"), 4, NOW)];
        shared.takes(&takes[0]);
        shared.files(&takes, true);
        let mut filed = NOW + FADES_MS;
        let mut last = NOW;
        // It ends without a word, at any moment of somebody's stay.
        for s in 0..600 {
            last = NOW + s * 1000;
            shared.tends(&[Block(0, 0)], NOBODY, last);
            let renewals = shared.renewals(false);
            if let Some(r) = renewals.first() {
                filed = r.full_ms;
            }
            shared.renewed(&renewals);
            let mut next = Shared::of(vec![(prop("0,0,3"), [("coin".into(), 4)].into(), filed)]);
            next.tends(&[], NOBODY, last + FADES_MS - 1);
            assert_eq!(next.count(&prop("0,0,3"), "coin"), 4, "{s}");
            next.tends(&[], NOBODY, last + FADES_MS + LAG_MS);
            assert_eq!(next.count(&prop("0,0,3"), "coin"), 0, "{s}");
        }
        // Once they are gone, or the zone stops, it is told to the second.
        assert_eq!(shared.renewals(true), [renewal(last + FADES_MS, 0)]);
        shared.tends(&[], NOBODY, last + 1000);
        assert_eq!(shared.renewals(false), [renewal(last + FADES_MS, 0)]);
        shared.renewed(&shared.renewals(false));
        assert!(shared.renewals(true).is_empty());
    }

    #[test]
    fn the_dead_have_all_again_when_they_are_as_laid_out_and_not_before() {
        let mut shared = Shared::default();
        shared.takes(&take(foe("0,0,1"), 4, NOW));
        assert_eq!(
            shared.news(),
            [("0,0,1".into(), [("coin".into(), 4)].into())]
        );
        assert!(shared.news().is_empty());
        // It lies far from where it lived, and someone is by it.
        let long = NOW + 3 * FADES_MS;
        assert!(shared.tends(&[], |_| Some(300), long).is_empty());
        assert_eq!(shared.count(&foe("0,0,1"), "coin"), 4);
        assert!(shared.clears("0,0,1", long + 10_000));
        assert_eq!(shared.count(&foe("0,0,1"), "coin"), 0);
        // One whose searching is told of late is empty for as long from then.
        shared.takes(&take(foe("0,0,1"), 4, long));
        shared.news();
        assert!(!shared.clears("0,0,1", long + 10_000));
        assert_eq!(shared.news().len(), 1);
        assert_eq!(shared.tends(&[], NOBODY, long + FADES_MS), ["0,0,1"]);
    }

    #[test]
    fn what_did_not_stand_is_there_again_and_the_file_has_the_last_word() {
        let mut shared = Shared::default();
        let (a, b) = (take(prop("0,0,3"), 4, NOW), take(prop("0,0,3"), 2, NOW));
        shared.takes(&a);
        shared.takes(&b);
        shared.corrects((prop("0,0,3"), [("coin".into(), 3)].into(), NOW + 5));
        assert_eq!(shared.count(&a.source, "coin"), 9);
        shared.back(std::slice::from_ref(&a));
        assert_eq!(shared.count(&a.source, "coin"), 5);
        shared.files(std::slice::from_ref(&b), true);
        assert_eq!(shared.count(&a.source, "coin"), 5);
        shared.files(std::slice::from_ref(&a), false);
        assert_eq!(shared.count(&a.source, "coin"), 9);
    }

    #[test]
    fn what_a_guest_had_of_the_dead_nobody_else_can_have() {
        let id = all(ZoneSourceKind::Foe).next().unwrap();
        let (item, _) = held(ZoneSourceKind::Foe, id).unwrap()[0];
        let mut shared = Shared::default();
        shared.aside(id, item, 1, NOW);
        shared.aside(id, "moon", 1, NOW);
        shared.aside("nobody", item, 1, NOW);
        assert_eq!((shared.count(&foe(id), item), shared.all.len()), (1, 1));
        assert!(shared.renewals(true).is_empty(), "nor is it in the file");
    }

    #[test]
    fn one_character_has_only_so_many_places_and_the_last_are_not_forgotten_for_more() {
        let growth = |n: usize| Source {
            kind: ZoneSourceKind::Growth,
            id: n.to_string(),
        };
        let (mut own, mut shared, mut takes) = (Own::default(), Shared::default(), Vec::new());
        let mut things = Things::default();
        let mut draws = |n, ms| {
            let mut springs = Springs {
                own: &mut own,
                shared: &mut shared,
                takes: &mut takes,
                shelves: Shelves {
                    things: &mut things,
                    who: "ann",
                    stands: Stands::Nowhere,
                    shelved: &mut Vec::new(),
                },
                ground: Ground {
                    heaps: &mut Heaps::default(),
                    whose: &Key::default(),
                    young: false,
                    player: 0,
                    reach: Reach::Been,
                    shifts: &mut Vec::new(),
                    id: None,
                },
                made_ms: 0,
                when: When { ms, hours: 0.0 },
            };
            let most = [("log".to_owned(), 1)].into();
            let offer = Offer {
                source: growth(n),
                most,
                full_ms: ms + 1000,
            };
            let took = springs.draws(offer, &[("log".to_owned(), 1)].into());
            took.map(|t| springs.takes(t)).is_ok()
        };
        assert!((0..MOST).all(|n| draws(n, NOW)));
        assert!(!draws(MOST, NOW) && !draws(0, NOW));
        assert!(draws(MOST, NOW + 1000));
    }
}
