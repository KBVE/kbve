//! What a character has, as the zone holds it, and which deeds it lets a page do to that.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use kbve_proto::kbve::chuckrpg::v1::{
    ZoneBag, ZoneDeal, ZoneDeed, ZoneDeedKind, ZoneHave, ZoneLying, ZonePile, ZonePlace, ZoneSheet,
    ZoneShelf, ZoneSkill, ZoneSource, ZoneSourceKind, ZoneVitals, zone_ask,
    zone_place::Place as At, zone_shelf,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::heaps::{ARROWS, Heap, Lift, Loose};
use crate::sources::{
    self, Counts, FADES_MS, NO_BAG, NONE, OVER_WORTH, OVER_XP, Offer, SHARED, SPENT, Source,
    Springs, Take, lesson, number,
};
use crate::things::{How, Reached, Shelved};

/// How many pages back a deed is known from before.
pub const PAGES: usize = 64;

/// What may be found at once, and how much of that comes back in an hour: by worth, and in
/// experience. The richest caves yield some 25,000 and 30,000 an hour to who works them best,
/// which is as much more as there may be for each hour a page had no line.
const WORTH: Allowance = Allowance {
    most: 50_000,
    hourly: 50_000,
    away: 25_000,
};
/// How much of that may be of no place the zone knows: what is fished, picked from pockets and the like, some 3,500
/// an hour at best, what chests and the dead have further out in the caves than is baked, and at once what lay on the ground in an old save.
const LOOSE: Allowance = Allowance {
    most: 25_000,
    hourly: 10_000,
    away: 10_000,
};
const LEARNT: Allowance = Allowance {
    most: 60_000,
    hourly: 60_000,
    away: 30_000,
};
const HOUR_MS: u64 = 3_600_000;
/// How many blocks to the east of one level the next is, as in src/stairs.ts.
const APART: i32 = 64;
/// How far out in the caves anyone could be, in blocks.
const FURTHEST: u32 = 2000;
const AWAY_MS: u64 = 8 * HOUR_MS;
/// How long a page has to send what it did while it had no line, from its first deed.
const SPARE_MS: i64 = 600_000;
/// How many things off the ground are told of that no save has yet.
const TOLD: usize = 128;
/// How many trades a sheet has that its save has not settled, and how many that it has. With as many of the first, there is no other.
const DEALS: usize = 16;
/// How many piles all of those have together, as they are written with every save of the sheet: one trade of the largest, and more.
const DEALT: usize = 256;
/// How many entries all the piles of one player have together, and those of one deed.
const PILED: usize = 384;
const PARTS: usize = 128;
/// The most that is worn at once, whatever the slots are called.
const WORN: usize = 16;
const COIN: &str = "coin";
/// What each first has where a save from before has only part of it, as `arrayed` in src/ally.ts and `stock` in src/saddle.ts.
const SWORD: &str = "iron-sword";
const DEED: &str = "horse-deed";
const NOWHERE: &str = "the zone knows no such place";
pub(crate) const OVER_MADE: &str = "more is made of it than could be by now";
const NO_WORK: &str = "that takes no work";
const UNPILED: &str = "there is not as much on that pile";
/// More than any vitals come to; the page holds them to its own.
const VIGOUR: f32 = 1000.0;
/// How far out a place can be, in metres.
const FAR: f32 = 10_000.0;

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("rules.json"))
        .expect("rules.json is as bake/rules.mjs writes it")
});

/// As src/rules.ts bakes it.
#[derive(Deserialize)]
struct Rules {
    items: BTreeMap<String, Item>,
    shops: BTreeMap<String, Shop>,
    works: BTreeMap<String, Work>,
    /// The experience each level takes in all, from the first.
    levels: BTreeMap<String, Vec<u32>>,
    starter: BTreeMap<String, u32>,
    /// How many cells a pack has with nothing on the back.
    cells: u32,
    bags: BTreeMap<String, Bag>,
    below: Below,
    growths: BTreeMap<String, Growth>,
    /// What a vein in the caves gives, by its ore.
    lodes: BTreeMap<String, Growth>,
    contracts: BTreeMap<String, Pay>,
    /// The most each place on the board pays.
    bounties: Vec<Pay>,
    /// What an altar takes for the way out, in coins.
    altar: u32,
}

pub fn altar_fee() -> u32 {
    RULES.altar
}

/// What one who goes with the player has of their own, or a horse.
#[derive(Deserialize)]
struct Bag {
    cells: u32,
    /// How many places there are to wear one thing.
    worn: usize,
    first: Counts,
}

impl Bag {
    /// Whether all of it can be there, packed as well as can be.
    fn fits(&self, has: &Counts) -> bool {
        cells(has, self.worn) <= self.cells.into()
    }
}

/// How many cells all of it takes at the least, with places to wear so many things.
fn cells(has: &Counts, worn: usize) -> u64 {
    let rows = (has.iter()).filter_map(|(item, n)| Some((RULES.items.get(item)?, *n)));
    let mut cells = 0;
    let mut spared = Vec::new();
    for (row, n) in rows.filter(|(_, n)| *n > 0) {
        let stack = row.stack.max(1);
        cells += u64::from(n.div_ceil(stack)) * u64::from(row.cells);
        if (n - 1).is_multiple_of(stack) {
            spared.push(u64::from(row.cells));
        }
    }
    spared.sort_unstable_by(|a, b| b.cmp(a));
    cells - spared.iter().take(worn).sum::<u64>()
}

/// How many cells more it takes than a pack has.
fn over(has: &Counts) -> u64 {
    let holds = has
        .keys()
        .filter_map(|item| RULES.items.get(item))
        .map(|i| i.holds);
    let room = RULES.cells + holds.max().unwrap_or(0);
    cells(has, WORN).saturating_sub(room.into())
}

/// The most piles a player can have with them.
pub fn piles() -> usize {
    let holds = RULES.items.values().map(|i| i.holds).max();
    (RULES.cells + holds.unwrap_or(0)) as usize + WORN
}

/// What an action takes from and each player has their own of.
#[derive(Deserialize)]
struct Growth {
    by: Vec<String>,
    most: BTreeMap<String, u32>,
    /// How many seconds after the first of it was had there is as much again.
    back: u32,
}

/// How much of the caves is baked, as `BELOW` in src/sources.ts.
#[derive(Deserialize)]
struct Below {
    levels: i32,
    x: i32,
    z: i32,
}

impl Below {
    /// Whether that is what a vein past all that is baked would be called.
    fn past(&self, id: &str) -> bool {
        let mut parts = id.strip_prefix("vein ").unwrap_or("").splitn(3, ',');
        let (x, z) = (parts.next().and_then(number), parts.next().and_then(number));
        let one = parts.next().and_then(|p| p.strip_prefix("vein "));
        let (Some(x), Some(z), Some(_)) = (x, z, one.and_then(number::<u16>)) else {
            return false;
        };
        let (x, z): (i32, i32) = (x, z);
        if x.unsigned_abs().max(z.unsigned_abs()) > FURTHEST {
            return false;
        }
        let level = (x + APART / 2).div_euclid(APART).clamp(0, self.levels - 1);
        (x - level * APART).abs() > self.x || z.abs() > self.z
    }
}

#[derive(Deserialize)]
struct Pay {
    coin: u32,
    xp: BTreeMap<String, u32>,
}

impl Pay {
    fn most(&self) -> BTreeMap<String, u32> {
        let xp = self.xp.iter().map(|(skill, &xp)| (lesson(skill), xp));
        xp.chain([(COIN.to_owned(), self.coin)]).collect()
    }
}

#[derive(Deserialize)]
struct Item {
    stack: u32,
    cells: u32,
    worth: u32,
    /// How many cells it adds where it is worn.
    #[serde(default)]
    holds: u32,
    /// What comes out of it when it is opened.
    opens: Option<(String, u32)>,
    /// How many pictures there are of it.
    #[serde(default)]
    prints: u32,
    #[serde(default)]
    sigil: bool,
}

pub fn is_item(item: &str) -> bool {
    RULES.items.contains_key(item)
}

pub fn is_sigil(item: &str) -> bool {
    RULES.items.get(item).is_some_and(|i| i.sigil)
}

pub fn prints(item: &str) -> u32 {
    RULES.items.get(item).map_or(0, |i| i.prints)
}

#[derive(Deserialize)]
struct Shop {
    wares: BTreeMap<String, u32>,
    pays: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct Work {
    skill: String,
    level: usize,
    outgrown: Option<usize>,
    takes: BTreeMap<String, u32>,
    /// The most that comes of it.
    makes: BTreeMap<String, u32>,
    /// The most it teaches.
    xp: u32,
}

impl Work {
    /// How many times it is done to make all that.
    fn times(&self, all: &Goods) -> Result<u64, &'static str> {
        all.iter().try_fold(0, |most: u64, (item, count)| {
            let each = self.makes.get(*item).ok_or("that work does not make it")?;
            Ok(most.max(count.div_ceil(u64::from(*each))))
        })
    }
}

struct Allowance {
    most: u64,
    hourly: u64,
    /// How much more there may be for each hour without a deed.
    away: u64,
}

impl Allowance {
    /// Draws so much, unless that is more than there is.
    fn draw(&self, from: &mut Pool, much: u64) -> bool {
        let much = much.saturating_mul(HOUR_MS);
        let spare = much.min(from.spare);
        let now = from.drawn.saturating_add(much - spare);
        let fits = now <= self.most * HOUR_MS;
        if fits {
            from.drawn = now;
            from.spare -= spare;
        }
        fits
    }

    fn refill(&self, pool: &mut Pool, ms: u64, now_ms: i64) {
        let back = ms.saturating_mul(self.hourly);
        let over = back.saturating_sub(pool.drawn);
        pool.drawn = pool.drawn.saturating_sub(back);
        if !(0..=SPARE_MS).contains(&pool.till_ms.saturating_sub(now_ms)) {
            pool.spare = 0;
        }
        // The larger of the two and not both, so that deeds do not keep it up.
        let spare = over.min(ms.min(AWAY_MS) * self.away);
        if spare > pool.spare {
            pool.spare = spare;
            pool.till_ms = now_ms.saturating_add(SPARE_MS);
        }
    }
}

/// What has been drawn of an allowance, and what there is beside it for a while, in 1 / `HOUR_MS`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Pool {
    drawn: u64,
    spare: u64,
    till_ms: i64,
}

/// What has been drawn of the allowances, and when they were last filled.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Drawn {
    worth: Pool,
    /// The part of `worth` that came of no place.
    loose: Pool,
    xp: Pool,
    /// 0 before the first deed.
    at_ms: i64,
}

/// What is owed for what was paid to a work.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Paid {
    /// Not yet enough for one more.
    part: BTreeMap<String, u32>,
    goods: u32,
    lessons: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vitals {
    pub health: f32,
    pub energy: f32,
    pub mana: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub foot: [f32; 3],
    pub yaw: f32,
    pub below: bool,
}

/// What was taken off the ground, by the deed that did it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    pub page: u32,
    pub seq: u32,
    #[serde(flatten)]
    pub loose: Loose,
}

/// A trade that was struck. One that is settled is told of still, as an older save can take the place of the one that has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Deal {
    pub table: u32,
    pub gave: Vec<Loose>,
    pub got: Vec<Loose>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub settled: bool,
}

/// What the player laid where the zone holds no ground, by the page that did and its number for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pile {
    pub page: u32,
    pub number: u32,
    pub items: Vec<Loose>,
}

impl Pile {
    /// Those a deed names.
    fn read(deed: &ZoneDeed) -> Result<Vec<Self>, &'static str> {
        if deed.piles.iter().map(|p| p.items.len()).sum::<usize>() > PARTS {
            return Err("more piles than one deed may name");
        }
        let one = |p: &ZonePile| {
            let items: Option<Vec<_>> = p.items.iter().map(Loose::read).collect();
            let items = items.filter(|i| !i.is_empty() && p.page > 0 && p.number > 0)?;
            let (page, number) = (p.page, p.number);
            Some(Self {
                page,
                number,
                items,
            })
        };
        let all: Option<Vec<_>> = deed.piles.iter().map(one).collect();
        all.ok_or("that is no pile")
    }

    /// The name a save has, as `calls` in src/tally.ts makes it.
    fn named(name: &str) -> Option<(u32, u32)> {
        let (page, number) = name.split_once('.')?;
        let (page, number) = (page.parse().ok()?, number.parse().ok()?);
        (page > 0 && number > 0).then_some((page, number))
    }

    fn is(&self, (page, number): (u32, u32)) -> bool {
        (self.page, self.number) == (page, number)
    }

    fn puts(&mut self, loose: Loose) -> Result<(), &'static str> {
        match self.items.iter_mut().find(|i| alike(i, &loose)) {
            Some(has) => {
                let count = has.count.checked_add(loose.count);
                has.count = count.ok_or("more than can be counted")?;
            }
            None => self.items.push(loose),
        }
        Ok(())
    }

    /// Takes so many out, the most like it first, and returns how many it lacks. An arrow may have broken where it lies.
    /// What is used up stays, with a count of 0.
    fn gives(&mut self, loose: &Loose) -> u32 {
        let mut left = loose.count;
        let mut takes = |is: &dyn Fn(&Loose) -> bool| {
            for has in &mut self.items {
                if left == 0 {
                    return;
                }
                if has.count > 0 && is(has) {
                    let n = left.min(has.count);
                    has.count -= n;
                    left -= n;
                }
            }
        };
        takes(&|i| alike(i, loose));
        takes(&|i| i.item == loose.item);
        if loose.item == ARROWS[1] {
            takes(&|i| i.item == ARROWS[0]);
        }
        left
    }

    fn wire(&self) -> ZonePile {
        ZonePile {
            page: self.page,
            number: self.number,
            items: self.items.iter().map(|i| i.wire(0)).collect(),
        }
    }
}

/// Whether two are the same but for how many.
fn alike(a: &Loose, b: &Loose) -> bool {
    let looks = |l: &Loose| (l.wear, l.tier, l.print);
    looks(a) == looks(b) && a.item == b.item && a.of == b.of && a.sigil == b.sigil
}

/// What is in all of them.
fn heaped(piles: &[Pile]) -> Goods<'_> {
    let mut all = Goods::new();
    for i in piles.iter().flat_map(|p| &p.items) {
        *all.entry(i.item.as_str()).or_default() += u64::from(i.count);
    }
    all
}

impl Deal {
    fn wire(&self) -> ZoneDeal {
        let wired = |all: &[Loose]| (1..).zip(all).map(|(n, l)| l.wire(n)).collect();
        ZoneDeal {
            table: self.table,
            gave: wired(&self.gave),
            got: wired(&self.got),
        }
    }
}

/// Kept as JSON; the page reads the first five of it, `bags`, `taken`, `deals` and `piles`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sheet {
    pub have: BTreeMap<String, u32>,
    pub skills: BTreeMap<String, u32>,
    pub vitals: Option<Vitals>,
    pub place: Option<Place>,
    /// The last deed weighed of each page, the newest page last.
    pub pages: Vec<(u32, u32)>,
    /// The last way out each of them paid an altar for and was refused, which is told anew whenever one joins.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub denied: Vec<(u32, u32)>,
    /// What was put down without a name, and may be found again for nothing.
    pub(crate) laid: BTreeMap<String, u32>,
    pub(crate) paid: BTreeMap<String, Paid>,
    pub(crate) drawn: Drawn,
    /// What is in each bag, by its name; None until that is taken over from the save.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bags: Option<BTreeMap<String, Counts>>,
    /// What came off the ground and is not as any other of its kind, for as long as no save has it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub taken: Vec<Taken>,
    /// The last trades, oldest first. What came by them is not in `taken`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deals: Vec<Deal>,
    /// What lies for the player alone; None until those a save has are taken over from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piles: Option<Vec<Pile>>,
}

/// What a save says of one bag.
#[derive(Clone, Debug)]
struct Within {
    name: &'static str,
    /// What is worn first.
    piles: Vec<(String, u64)>,
    /// What it comes with, as it was never seen.
    first: Vec<&'static str>,
}

/// What a save says of the bags, for a character whose sheet does not yet.
#[derive(Clone, Debug, Default)]
pub struct Filling {
    /// How many of each the player themselves had then.
    pack: BTreeMap<String, u64>,
    bags: Vec<Within>,
    /// The page that made it and the last deed that is in it.
    told: Option<(u32, u32)>,
}

impl Filling {
    pub fn of(save: &Value) -> Self {
        let pile = |item: &Value| -> Option<(String, u64)> {
            let count = item["count"].as_f64().filter(|c| *c >= 1.0)?;
            Some((item["item_ref"].as_str()?.to_owned(), count as u64))
        };
        let grids = save["kept"]["grids"].as_object();
        let of = |grid: &Value| -> Vec<_> {
            let placed = grid["placed"].as_array().into_iter().flatten();
            placed.filter_map(|p| pile(&p["item"])).collect()
        };
        let named = |is: &dyn Fn(&str) -> bool| -> Option<Vec<_>> {
            let all = grids?
                .iter()
                .filter(|(name, grid)| is(name) && grid.is_object());
            let all: Vec<_> = all.map(|(_, grid)| of(grid)).collect();
            (!all.is_empty()).then(|| all.concat())
        };

        let worn = save["kept"]["worn"]["by_slot"].as_object();
        let mut mine: Vec<_> = (worn.into_iter().flat_map(|w| w.values()))
            .filter_map(pile)
            .collect();
        mine.extend(named(&|n| n == "pack").unwrap_or_default());
        let over = save["over"].as_array().into_iter().flatten();
        mine.extend(over.filter_map(|o| Some((o["ref"].as_str()?.into(), o["count"].as_u64()?))));
        let mut pack = BTreeMap::new();
        for (item, count) in mine {
            let had: &mut u64 = pack.entry(item).or_default();
            *had = had.saturating_add(count);
        }

        let bags = RULES.bags.iter().map(|(name, bag)| {
            let carried = named(&|n| n == name);
            let horse = name.strip_prefix("saddle:");
            let on = match horse {
                Some(horse) => format!("tack:{horse}:"),
                None => format!("{name}:"),
            };
            let worn = named(&|n| n.starts_with(&on));
            let before = named(&|n| n.strip_suffix(" worn") == Some(name));
            let first = bag.first.keys().map(String::as_str);
            let first = first.filter(|item| match (horse, *item) {
                (Some(_), DEED) => carried.is_none(),
                (None, SWORD) => worn.is_none(),
                (Some(_), _) => worn.is_none(),
                (None, _) => worn.is_none() && before.is_none(),
            });
            let first = first.collect();
            let all = [worn, before, carried].into_iter().flatten().flatten();
            Within {
                name,
                piles: all.take(bag.cells as usize + bag.worn).collect(),
                first,
            }
        });
        let number = |n: usize| u32::try_from(save["told"][n].as_u64()?).ok();
        Self {
            pack,
            bags: bags.collect(),
            told: number(0).zip(number(1)),
        }
    }

    /// Whether the save was made before that deed was done, if it is of the
    /// page that made it.
    pub fn precedes(&self, page: u32, seq: u32) -> Option<bool> {
        let (_, last) = self.told.filter(|told| told.0 == page)?;
        Some(seq > last)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weighed {
    Done,
    /// It was weighed before.
    Again,
    /// Not done, and why, for the log.
    Refused(&'static str),
}

/// Why something does not change hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untraded {
    /// Who offers it has not as much.
    Short,
    /// Whoever it is for has no room for it.
    NoRoom,
    /// Who gives it is too new to give as much.
    TooNew,
    /// There is no place to keep it beside the trades that no save has settled.
    Unsettled,
}

/// What lies about in a save under a name, wherever that is.
fn named(save: &Value) -> impl Iterator<Item = ((u32, u32), Loose)> {
    let all = [save, &save["outside"], &save["aside"]].map(|of| of["drops"].as_array());
    all.into_iter().flatten().flatten().filter_map(|one| {
        let name = Pile::named(one["pile"].as_str()?)?;
        let number = |of: &str| one[of].as_f64().filter(|n| *n >= 0.0);
        let loose = Loose {
            item: one["ref"].as_str()?.to_owned(),
            count: number("count").map_or(1, |n| n as u32),
            wear: number("wear").map_or(0, |n| n.round() as u32),
            print: number("print").map(|n| n as u32),
            sigil: one["sigil"].as_str().map(str::to_owned),
            ..Loose::default()
        };
        Some((name, Loose::read(&loose.wire(0))?))
    })
}

/// What of one thing is found: so many that were laid down before, and so many weighed at what `each` is worth.
#[derive(Clone, Debug, PartialEq)]
pub struct Find {
    pub item: String,
    pub given: u64,
    pub plain: u64,
    pub each: u64,
}

/// How many of each thing.
type Goods<'a> = BTreeMap<&'a str, u64>;

/// What a deed gives and takes, each item once.
#[derive(Default)]
struct Change<'a> {
    gains: Goods<'a>,
    gone: Goods<'a>,
    learnt: BTreeMap<&'a str, u64>,
}

impl<'a> Change<'a> {
    fn of(deed: &'a ZoneDeed) -> Result<Self, &'static str> {
        if deed.changes.len() > RULES.items.len() || deed.learnt.len() > RULES.levels.len() {
            return Err("more changes than there are items");
        }
        let mut all: BTreeMap<&str, i64> = BTreeMap::new();
        for c in &deed.changes {
            if !RULES.items.contains_key(&c.r#ref) {
                return Err("no such item");
            }
            *all.entry(&c.r#ref).or_default() += i64::from(c.by);
        }
        let mut of = Self::default();
        for (item, by) in all {
            match by {
                0 => {}
                1.. => _ = of.gains.insert(item, by.unsigned_abs()),
                _ => _ = of.gone.insert(item, by.unsigned_abs()),
            }
        }
        for l in deed.learnt.iter().filter(|l| l.xp > 0) {
            if !RULES.levels.contains_key(&l.skill) {
                return Err("no such profession");
            }
            *of.learnt.entry(&l.skill).or_default() += u64::from(l.xp);
        }
        Ok(of)
    }
}

fn add(to: &mut BTreeMap<String, u32>, what: &str, much: u64) -> Result<(), &'static str> {
    let had = to.get(what).copied().unwrap_or(0);
    let now = u64::from(had).saturating_add(much);
    let now = u32::try_from(now).map_err(|_| "more than can be counted")?;
    if now > 0 {
        to.insert(what.to_owned(), now);
    }
    Ok(())
}

fn take(from: &mut BTreeMap<String, u32>, what: &str, much: u64) -> bool {
    let had = u64::from(from.get(what).copied().unwrap_or(0));
    let Some(left) = had.checked_sub(much) else {
        return false;
    };
    if left == 0 {
        from.remove(what);
    } else {
        from.insert(what.to_owned(), left as u32);
    }
    true
}

/// Takes as much as there is, and returns how much that was.
fn spare(from: &mut Counts, what: &str, much: u64) -> u64 {
    let much = much.min(from.get(what).copied().unwrap_or(0).into());
    take(from, what, much);
    much
}

/// What all of it comes to at `prices`, or None where one has none.
fn bill(all: &BTreeMap<&str, u64>, prices: &BTreeMap<String, u32>) -> Option<u64> {
    all.iter().try_fold(0u64, |sum, (item, count)| {
        let each = u64::from(*prices.get(*item)?);
        Some(sum.saturating_add(each.saturating_mul(*count)))
    })
}

impl Sheet {
    /// A new character's.
    pub fn starter() -> Self {
        Self {
            have: RULES.starter.clone(),
            bags: Some(
                (RULES.bags.iter())
                    .map(|(name, bag)| (name.clone(), bag.first.clone()))
                    .collect(),
            ),
            piles: Some(Vec::new()),
            ..Self::default()
        }
    }

    /// Of a save made before there were sheets, or by a guest, held to what could be.
    pub fn of_save(save: &Value) -> Self {
        let mut sheet = Self::default();
        let known = |item: &Value| -> Option<(&'static str, &'static Item, u64)> {
            let (name, row) = RULES.items.get_key_value(item["item_ref"].as_str()?)?;
            let count = item["count"].as_f64().filter(|c| *c >= 1.0)?;
            Some((name, row, count as u64))
        };
        let mut holds = 0;
        if let Some(worn) = save["kept"]["worn"]["by_slot"].as_object() {
            for (name, row, _) in worn.values().filter_map(known).take(WORN) {
                holds = holds.max(row.holds);
                _ = add(&mut sheet.have, name, 1);
            }
        }
        let mut free = RULES.cells + holds;
        if let Some(placed) = save["kept"]["grids"]["pack"]["placed"].as_array() {
            for (name, row, count) in placed.iter().filter_map(|p| known(&p["item"])) {
                let Some(left) = free.checked_sub(row.cells) else {
                    continue;
                };
                free = left;
                _ = add(&mut sheet.have, name, count.min(u64::from(row.stack)));
            }
        }
        // What the pack had no room for is laid at their feet; held to a pack's worth.
        let mut spare = RULES.cells;
        for one in save["over"].as_array().into_iter().flatten() {
            let row = one["ref"]
                .as_str()
                .and_then(|r| RULES.items.get_key_value(r));
            let (Some((name, row)), Some(count)) = (row, one["count"].as_u64()) else {
                continue;
            };
            let piles = count.div_ceil(u64::from(row.stack.max(1)));
            let Some(left) = piles
                .checked_mul(row.cells.into())
                .and_then(|cells| u64::from(spare).checked_sub(cells))
            else {
                continue;
            };
            spare = left as _;
            _ = add(&mut sheet.have, name, count);
        }
        if let Some(skills) = save["skills"].as_object() {
            for (skill, xp) in skills {
                let most = RULES.levels.get(skill).and_then(|l| l.last());
                if let (Some(most), Some(xp)) = (most, xp.as_f64()) {
                    _ = add(&mut sheet.skills, skill, (xp as u64).min(u64::from(*most)));
                }
            }
        }
        // An older save has no energy or mana, which is to say all of it.
        let vital = |name: &str| save[name].as_f64().map_or(VIGOUR, |v| v as f32);
        if save["health"].is_number() {
            sheet.feels(&ZoneVitals {
                health: vital("health"),
                energy: vital("energy"),
                mana: vital("mana"),
            });
        }
        let at = &save["outside"]["at"];
        let metres = |name: &str| {
            let v = at[name].as_f64()? as f32;
            (v.abs() <= FAR).then_some(v)
        };
        if let (Some(x), Some(z)) = (metres("x"), metres("z")) {
            sheet.place = Some(Place {
                foot: [x, metres("y").unwrap_or(0.0), z],
                yaw: metres("yaw").unwrap_or(0.0),
                below: false,
            });
        }
        sheet.fill(&Filling::of(save));
        // Nothing was laid by it, so what lies there with a name is held to what may be found at once.
        let mut worth = LOOSE.most;
        for (_, loose) in named(save) {
            let each = u64::from(RULES.items[&loose.item].worth) * u64::from(loose.count);
            if let Some(left) = worth.checked_sub(each) {
                worth = left;
                _ = add(&mut sheet.laid, &loose.item, loose.count.into());
            }
        }
        sheet.names(save);
        sheet
    }

    /// Gives what a save has lying the name it has there, once, as far as it was laid down.
    pub fn names(&mut self, save: &Value) {
        if self.piles.is_some() {
            return;
        }
        let [whole, broken] = ARROWS;
        for (name, mut loose) in named(save) {
            let mut count = spare(&mut self.laid, &loose.item, loose.count.into());
            if loose.item == broken {
                count += spare(&mut self.laid, whole, u64::from(loose.count) - count);
            }
            loose.count = count as u32;
            let item = loose.item.clone();
            if count > 0 && self.heaps(name, loose).is_err() {
                _ = add(&mut self.laid, &item, count);
            }
        }
        self.piles.get_or_insert_default();
    }

    /// Puts something on a pile of theirs, or begins it.
    fn heaps(&mut self, name: (u32, u32), loose: Loose) -> Result<(), &'static str> {
        let piles = self.piles.get_or_insert_default();
        let had: usize = piles.iter().map(|p| p.items.len()).sum();
        let pile = piles.iter_mut().find(|p| p.is(name));
        if had >= PILED
            && !(pile.as_ref()).is_some_and(|p| p.items.iter().any(|i| alike(i, &loose)))
        {
            return Err("too much lies about of theirs");
        }
        if let Some(pile) = pile {
            return pile.puts(loose);
        }
        let ((page, number), items) = (name, vec![loose]);
        piles.push(Pile {
            page,
            number,
            items,
        });
        Ok(())
    }

    /// Takes what is named off their piles, or for one who `finds` it what a page from before laid without a name.
    fn unheaps(&mut self, all: &[Pile], finds: bool) -> Result<(), &'static str> {
        let piles = self.piles.get_or_insert_default();
        for from in all {
            let pile = piles.iter_mut().find(|p| p.is((from.page, from.number)));
            let mut none = Pile {
                items: Vec::new(),
                ..*from
            };
            let pile = pile.unwrap_or(&mut none);
            for loose in &from.items {
                let lacks = u64::from(pile.gives(loose));
                // Piles from before they had names are only in `laid`, and nobody gets more out of it than they laid.
                if lacks > 0 && !(finds && spare(&mut self.laid, &loose.item, lacks) == lacks) {
                    return Err(UNPILED);
                }
            }
        }
        piles.retain_mut(|p| {
            p.items.retain(|i| i.count > 0);
            !p.items.is_empty()
        });
        Ok(())
    }

    /// Takes over what the save has in the bags, once and as far as they can hold it.
    pub fn fill(&mut self, from: &Filling) {
        if self.bags.is_some() {
            return;
        }
        // What they have beyond what they had then may have come out of a bag since.
        let mut since: BTreeMap<&str, u64> = BTreeMap::new();
        for (item, &n) in &self.have {
            let had = from.pack.get(item).copied().unwrap_or(0);
            since.insert(item, u64::from(n).saturating_sub(had));
        }
        let mut bags = BTreeMap::new();
        for Within { name, piles, first } in &from.bags {
            let bag = &RULES.bags[*name];
            let mut has = Counts::new();
            let piles = piles.iter().map(|(item, count)| (item.as_str(), *count));
            let old = piles.map(|(item, count)| {
                let out = since.get_mut(item);
                let less = out.map_or(0, |out| {
                    let less = count.min(*out);
                    *out -= less;
                    less
                });
                (item, count - less)
            });
            let old: Vec<_> = old.collect();
            let old = old.into_iter().map(|(item, count)| (item, count, true));
            let first = first
                .iter()
                .map(|&item| (item, bag.first[item].into(), false));
            for (item, count, laid) in old.chain(first) {
                let Some(row) = RULES.items.get(item) else {
                    continue;
                };
                let count = count.min(row.stack.into());
                let mut with = has.clone();
                if count > 0 && add(&mut with, item, count).is_ok() && bag.fits(&with) {
                    has = with;
                    if laid {
                        spare(&mut self.laid, item, count);
                    }
                }
            }
            bags.insert((*name).to_owned(), has);
        }
        self.bags = Some(bags);
    }

    /// What a deed that is not weighed yet would find of no place, if it is let through, each thing once.
    pub fn found(&self, page: u32, deed: &ZoneDeed) -> Vec<Find> {
        let work = || {
            RULES
                .works
                .get(&deed.by)
                .is_some_and(|w| w.takes.is_empty())
        };
        let finds = match deed.kind() {
            ZoneDeedKind::Found => true,
            ZoneDeedKind::Made => work(),
            _ => false,
        };
        if !finds || deed.seq <= self.ack(page) {
            return Vec::new();
        }
        let Ok(change) = Change::of(deed) else {
            return Vec::new();
        };
        let find = |(item, much): (&str, u64)| {
            let laid = self.laid.get(item).copied().unwrap_or(0).into();
            let given = match deed.piles.is_empty() {
                true => much.min(laid),
                false => much,
            };
            Find {
                item: item.to_owned(),
                given,
                plain: much - given,
                each: RULES.items[item].worth.into(),
            }
        };
        change.gains.into_iter().map(find).collect()
    }

    /// Weighs a deed of `page`, which may take from `springs`.
    pub fn deed(&mut self, page: u32, deed: &ZoneDeed, springs: &mut Springs) -> Weighed {
        if deed.seq <= self.ack(page) {
            return Weighed::Again;
        }
        // No other deed touches them, and they are the most there is to copy.
        let kept = deed.piles.is_empty().then(|| self.piles.take());
        let mut after = self.clone();
        let done = after.does(page, deed, springs);
        if matches!(done, Err(OVER_MADE)) {
            self.unpays(deed);
        }
        let done = done.map(|had| {
            *self = after;
            springs.takes(had.takes);
            if let Some(shelved) = had.shelved {
                springs.shelves(shelved);
            }
            if let Some(heap) = had.laid {
                springs.ground.lays(heap, springs.when.ms);
            }
            if let Some(lift) = had.lifted {
                springs.ground.lifts(lift);
            }
        });
        if let Some(piles) = kept {
            self.piles = piles;
        }
        self.passes(page, deed.seq);
        done.map_or_else(Weighed::Refused, |()| Weighed::Done)
    }

    /// A deed of `page` was weighed.
    pub fn passes(&mut self, page: u32, seq: u32) {
        match self.pages.iter_mut().find(|p| p.0 == page) {
            Some(known) => known.1 = seq,
            // Told of by a later page, which stays the newest.
            None => {
                let at = self.pages.len().saturating_sub(1);
                self.pages.insert(at, (page, seq));
            }
        }
        self.forgets();
    }

    fn forgets(&mut self) {
        let over = self.pages.len().saturating_sub(PAGES);
        self.pages.drain(..over);
        let pages = &self.pages;
        self.denied.retain(|d| pages.iter().any(|p| p.0 == d.0));
    }

    /// An altar did not let someone go for that deed of `page`.
    pub fn denies(&mut self, page: u32, seq: u32) {
        self.denied.retain(|d| d.0 != page);
        self.denied.push((page, seq));
    }

    /// A page joins, and is known from here on as the newest.
    pub fn meets(&mut self, page: u32) {
        let ack = self.ack(page);
        self.pages.retain(|p| p.0 != page);
        self.pages.push((page, ack));
        self.forgets();
    }

    /// Takes off the end of an offer what they have not. Returns whether that was any.
    pub fn cuts(&self, offer: &mut Vec<Loose>) -> bool {
        let mut left: BTreeMap<String, u32> = BTreeMap::new();
        let mut cut = false;
        for loose in offer.iter_mut() {
            let has = self.have.get(&loose.item).copied().unwrap_or(0);
            let left = left.entry(loose.item.clone()).or_insert(has);
            let count = loose.count.min(*left);
            *left -= count;
            cut |= count < loose.count;
            loose.count = count;
        }
        offer.retain(|l| l.count > 0);
        cut
    }

    /// Whether another trade would push one out that its save has not settled.
    pub fn dealt(&self) -> bool {
        self.deals.iter().filter(|d| !d.settled).count() >= DEALS
    }

    /// The sheet after `gives` went to another for `gets` at that `table`, whose giver may be too `young` for that to be had for nothing.
    pub fn traded(
        &self,
        table: u32,
        [gives, gets]: [&[Loose]; 2],
        young: bool,
        now_ms: i64,
    ) -> Result<Self, Untraded> {
        let mut after = self.clone();
        for loose in gives {
            if !take(&mut after.have, &loose.item, loose.count.into()) {
                return Err(Untraded::Short);
            }
        }
        let mut goods = Goods::new();
        for loose in gets {
            add(&mut after.have, &loose.item, loose.count.into()).map_err(|_| Untraded::NoRoom)?;
            *goods.entry(&loose.item).or_default() += u64::from(loose.count);
        }
        // One who had more than a pack holds may still have no more of it than that.
        if over(&after.have) > over(&self.have) {
            return Err(Untraded::NoRoom);
        }
        if young {
            after.fills(now_ms);
            if !WORTH.draw(&mut after.drawn.worth, worth(&goods, |n| *n)) {
                return Err(Untraded::TooNew);
            }
        }
        after.deals.push(Deal {
            table,
            gave: gives.to_vec(),
            got: gets.to_vec(),
            settled: false,
        });
        after.sheds();
        if after.dealt_piles() > DEALT {
            return Err(Untraded::Unsettled);
        }
        Ok(after)
    }

    /// Its save has settled the trades of these tables, and no others.
    pub fn settles(&mut self, tables: &[u32]) {
        for deal in &mut self.deals {
            deal.settled = tables.contains(&deal.table);
        }
        self.sheds();
    }

    fn dealt_piles(&self) -> usize {
        self.deals.iter().map(|d| d.gave.len() + d.got.len()).sum()
    }

    /// Lets go of the oldest trades that are settled, and of no others, until the rest are few enough.
    fn sheds(&mut self) {
        let mut settled = self.deals.iter().filter(|d| d.settled).count();
        let mut piles = self.dealt_piles();
        self.deals.retain(|d| {
            let goes = d.settled && (settled > DEALS || piles > DEALT);
            if goes {
                settled -= 1;
                piles -= d.gave.len() + d.got.len();
            }
            !goes
        });
    }

    /// Whether another page has played since this one did.
    pub fn outlived(&self, page: u32) -> bool {
        self.knows(page) && self.pages.last().is_some_and(|p| p.0 != page)
    }

    pub fn knows(&self, page: u32) -> bool {
        self.pages.iter().any(|p| p.0 == page)
    }

    /// The last deed of a page that was weighed, 0 for none.
    pub fn ack(&self, page: u32) -> u32 {
        self.pages.iter().find(|p| p.0 == page).map_or(0, |p| p.1)
    }

    /// A save has all in it up to that deed of that page: what was taken by then need not be told of.
    pub fn saved(&mut self, (page, seq): (u32, u32)) {
        let at = |page| self.pages.iter().position(|p| p.0 == page);
        let Some(last) = at(page) else {
            return;
        };
        let after = |t: &Taken| {
            if t.page == page {
                t.seq > seq
            } else {
                at(t.page) > Some(last)
            }
        };
        let left = self.taken.iter().filter(|t| after(t)).cloned().collect();
        self.taken = left;
    }

    pub fn feels(&mut self, vitals: &ZoneVitals) {
        let all = [vitals.health, vitals.energy, vitals.mana];
        if all.iter().all(|v| v.is_finite()) {
            let [health, energy, mana] = all.map(|v| v.clamp(0.0, VIGOUR));
            self.vitals = Some(Vitals {
                health,
                energy,
                mana,
            });
        }
    }

    pub fn wire(&self) -> ZoneSheet {
        let wired = |all: &Counts| {
            let all = all.iter().map(|(item, &count)| ZoneHave {
                r#ref: item.clone(),
                count,
            });
            all.collect()
        };
        ZoneSheet {
            have: wired(&self.have),
            bags: (self.bags.iter().flatten())
                .map(|(name, has)| ZoneBag {
                    name: name.clone(),
                    have: wired(has),
                })
                .collect(),
            skills: (self.skills.iter())
                .map(|(skill, &xp)| ZoneSkill {
                    skill: skill.clone(),
                    xp,
                })
                .collect(),
            vitals: self.vitals.map(|v| ZoneVitals {
                health: v.health,
                energy: v.energy,
                mana: v.mana,
            }),
            taken: self.taken.iter().map(|t| t.loose.wire(0)).collect(),
            deals: self.deals.iter().map(Deal::wire).collect(),
            piles: self.piles.iter().flatten().map(Pile::wire).collect(),
        }
    }

    /// Does a deed, or part of one that is refused.
    fn does(
        &mut self,
        page: u32,
        deed: &ZoneDeed,
        springs: &mut Springs,
    ) -> Result<Had, &'static str> {
        let mut change = Change::of(deed)?;
        let (from, to) = (place(&deed.from)?, place(&deed.to)?);
        let bag = match (deed.kind(), from, to, &deed.heap) {
            (ZoneDeedKind::Moved, .., None) | (_, None, None, None) => None,
            (ZoneDeedKind::Used, Some(At::Bag(name)), None, None) => Some(name),
            (ZoneDeedKind::Laid, from, Some(At::Lying(new)), Some(_))
                if *new == ZoneLying::default() =>
            {
                match from {
                    None => None,
                    Some(At::Bag(name)) => Some(name),
                    Some(_) => return Err(NOWHERE),
                }
            }
            _ => return Err(NOWHERE),
        };
        self.fills(springs.when.ms);
        let piles = Pile::read(deed)?;
        let named = !piles.is_empty();
        let fits = match deed.kind() {
            ZoneDeedKind::Found => true,
            ZoneDeedKind::Laid => deed.heap.is_none(),
            // What is no more, though nobody took it.
            ZoneDeedKind::Used => {
                from.is_none()
                    && deed.by.is_empty()
                    && deed.changes.is_empty()
                    && deed.learnt.is_empty()
            }
            _ => false,
        };
        if named && !fits {
            return Err("that is done with no pile");
        }
        let mut had = Had::default();
        let mut there = change.gone.clone();
        match bag {
            Some(name) if deed.heap.is_some() => self.lifts(name, &there)?,
            Some(name) => self.spends(name, &mut there)?,
            None => self.gives(&there)?,
        }
        match deed.kind() {
            ZoneDeedKind::Unspecified => return Err("no such kind of deed"),
            ZoneDeedKind::Moved => {
                had = self.moves(page, deed, (from, to), &mut change, springs)?;
            }
            ZoneDeedKind::Found => {
                if !change.gone.is_empty() {
                    return Err("something found is gone");
                }
                if !named {
                    self.finds(&change.gains)?;
                } else if heaped(&piles) == change.gains {
                    self.unheaps(&piles, true)?;
                } else {
                    return Err("what is found is not what is off the piles");
                }
            }
            ZoneDeedKind::Used if named => self.unheaps(&piles, false)?,
            ZoneDeedKind::Used => {
                if !change.gains.is_empty() {
                    return Err("something used is had");
                }
                for (item, &count) in &there {
                    if let Some((within, each)) = &RULES.items[*item].opens {
                        add(&mut self.laid, within, count * u64::from(*each))?;
                    }
                }
            }
            ZoneDeedKind::Laid => {
                if !change.gains.is_empty() {
                    return Err("something laid down is had");
                }
                if let Some(heap) = &deed.heap {
                    if !(deed.by.is_empty() && change.learnt.is_empty()) {
                        return Err(NO_WORK);
                    }
                    let (by, now) = ((page, deed.seq), springs.when.ms);
                    let heap = (springs.ground).lay(heap, by, &change.gone, now)?;
                    had.laid = Some(heap);
                } else {
                    let mut rest = change.gone.clone();
                    for (item, count) in heaped(&piles) {
                        let left = rest.get(item).and_then(|n| n.checked_sub(count));
                        rest.insert(item, left.ok_or("more is on the piles than was laid")?);
                    }
                    for (item, &count) in &rest {
                        add(&mut self.laid, item, count)?;
                    }
                    for pile in &piles {
                        for loose in &pile.items {
                            self.heaps((pile.page, pile.number), loose.clone())?;
                        }
                    }
                }
            }
            ZoneDeedKind::Bought => {
                let shop = shop(&deed.by)?;
                let asked = bill(&change.gains, &shop.wares).ok_or("it is not for sale there")?;
                pays(&change.gone, asked)?;
            }
            ZoneDeedKind::Sold => {
                let shop = shop(&deed.by)?;
                let paid = bill(&change.gone, &shop.pays).ok_or("it is not bought there")?;
                pays(&change.gains, paid)?;
            }
            ZoneDeedKind::Made => {
                let work = RULES.works.get(&deed.by).ok_or("no such work")?;
                if work.takes.is_empty() {
                    self.finds(&change.gains)?;
                } else {
                    self.makes(&deed.by, work, &mut change)?;
                }
            }
        }
        for (item, &count) in &change.gains {
            add(&mut self.have, item, count)?;
        }
        let xp = change.learnt.values().sum();
        if !LEARNT.draw(&mut self.drawn.xp, xp) {
            return Err(OVER_XP);
        }
        for (skill, &xp) in &change.learnt {
            add(&mut self.skills, skill, xp)?;
        }
        Ok(had)
    }

    /// Weighs what goes from one place to another, and leaves what comes to the player in `change`.
    fn moves(
        &mut self,
        page: u32,
        deed: &ZoneDeed,
        (from, to): (Option<&At>, Option<&At>),
        change: &mut Change,
        springs: &mut Springs,
    ) -> Result<Had, &'static str> {
        if deed.changes.iter().any(|c| c.by <= 0) {
            return Err("something that is moved is gone");
        }
        if change.gains.is_empty() && change.learnt.is_empty() {
            return Err("nothing is moved");
        }
        let sourced = matches!(from, Some(At::Source(_)));
        if !sourced && !(deed.by.is_empty() && change.learnt.is_empty()) {
            return Err(NO_WORK);
        }
        let mut had = Had::default();
        match (from, to) {
            (None, Some(At::Bag(_) | At::Shelf(_))) => self.gives(&change.gains)?,
            (Some(At::Bag(name)), Some(At::Bag(other))) if name == other => {
                return Err("it is there already");
            }
            (Some(At::Bag(name)), None | Some(At::Bag(_) | At::Shelf(_))) => {
                self.lifts(name, &change.gains)?;
            }
            (Some(At::Source(source)), None | Some(At::Bag(_))) => {
                had.takes = self.sources(source, &deed.by, change, springs)?;
            }
            (Some(At::Shelf(shelf)), None | Some(At::Bag(_))) => {
                let Some(zone_shelf::At::Take(id)) = shelf.at else {
                    return Err(NOWHERE);
                };
                let ask = zone_ask::Ask::Take(id);
                let reached = reached(shelf, &ask, &change.gains, springs)?;
                if !reached.held && !WORTH.draw(&mut self.drawn.worth, worth(&change.gains, |n| *n))
                {
                    return Err(OVER_WORTH);
                }
                had.shelved = Some(reached.shelved);
            }
            (Some(At::Lying(lying)), None | Some(At::Bag(_))) => {
                let now = springs.when.ms;
                let gathers = to.is_some();
                let lift = (springs.ground).lift(lying, page, &change.gains, gathers, now)?;
                if lift.young && !WORTH.draw(&mut self.drawn.worth, worth(&change.gains, |n| *n)) {
                    return Err(OVER_WORTH);
                }
                if !lift.loose.plain() {
                    let over = (self.taken.len() + 1).saturating_sub(TOLD);
                    self.taken.drain(..over);
                    let (seq, loose) = (deed.seq, lift.loose.clone());
                    self.taken.push(Taken { page, seq, loose });
                }
                had.lifted = Some(lift);
            }
            _ => return Err(NOWHERE),
        }
        match to {
            None => return Ok(had),
            Some(At::Bag(name)) => self.stows(name, &change.gains)?,
            Some(At::Shelf(shelf)) => {
                let Some(zone_shelf::At::Put(put)) = &shelf.at else {
                    return Err(NOWHERE);
                };
                let ask = zone_ask::Ask::Put(put.clone());
                let mut shelved = reached(shelf, &ask, &change.gains, springs)?.shelved;
                if let How::Puts { kept, .. } = &mut shelved.how {
                    *kept = !springs.ground.young;
                }
                had.shelved = Some(shelved);
            }
            Some(_) => return Err(NOWHERE),
        }
        change.gains.clear();
        Ok(had)
    }

    fn gives(&mut self, all: &Goods) -> Result<(), &'static str> {
        for (item, &count) in all {
            if !take(&mut self.have, item, count) {
                return Err("they have not as much");
            }
        }
        Ok(())
    }

    fn lifts(&mut self, name: &str, all: &Goods) -> Result<(), &'static str> {
        if !RULES.bags.contains_key(name) {
            return Err(NO_BAG);
        }
        let Some(bags) = &mut self.bags else {
            // What is in it is not known yet, so it comes in as it did before there were bags.
            let worth = self.unlaid(all);
            return if WORTH.draw(&mut self.drawn.worth, worth) {
                Ok(())
            } else {
                Err(OVER_WORTH)
            };
        };
        let has = bags.entry(name.to_owned()).or_default();
        if all.iter().all(|(item, &count)| take(has, item, count)) {
            Ok(())
        } else {
            Err(SPENT)
        }
    }

    /// Something of a bag's own is gone. Before what is in it is known, `all`
    /// is left with only as much as surely was.
    fn spends(&mut self, name: &str, all: &mut Goods) -> Result<(), &'static str> {
        if self.bags.is_some() || !RULES.bags.contains_key(name) {
            return self.lifts(name, all);
        }
        for (item, count) in all {
            *count = spare(&mut self.laid, item, *count);
        }
        Ok(())
    }

    fn stows(&mut self, name: &str, all: &Goods) -> Result<(), &'static str> {
        let bag = RULES.bags.get(name).ok_or(NO_BAG)?;
        let Some(bags) = &mut self.bags else {
            return (all.iter()).try_for_each(|(item, &n)| add(&mut self.laid, item, n));
        };
        let has = bags.entry(name.to_owned()).or_default();
        for (item, &count) in all {
            add(has, item, count)?;
        }
        if bag.fits(has) {
            Ok(())
        } else {
            Err("there is no room in that bag")
        }
    }

    /// Weighs what is taken from a source.
    fn sources(
        &mut self,
        source: &ZoneSource,
        by: &str,
        change: &Change,
        springs: &mut Springs,
    ) -> Result<Vec<Take>, &'static str> {
        let offer = self.offer(source, by, change, springs)?;
        let gains = change.gains.iter().map(|(item, &n)| ((*item).into(), n));
        let learnt = change.learnt.iter().map(|(skill, &xp)| (lesson(skill), xp));
        let takes = springs.draws(offer, &gains.chain(learnt).collect())?;
        if !WORTH.draw(&mut self.drawn.worth, worth(&change.gains, |n| *n)) {
            return Err(OVER_WORTH);
        }
        Ok(takes)
    }

    /// What there is at a source, for one who takes from it by that action.
    fn offer(
        &self,
        source: &ZoneSource,
        by: &str,
        change: &Change,
        springs: &Springs,
    ) -> Result<Offer, &'static str> {
        let (kind, id) = (source.kind(), source.id.as_str());
        let when = &springs.when;
        if !by.is_empty() && kind != ZoneSourceKind::Growth {
            return Err(NO_WORK);
        }
        let (most, full_ms) = match kind {
            ZoneSourceKind::Unspecified => return Err(NONE),
            ZoneSourceKind::Prop | ZoneSourceKind::Foe => {
                let held = sources::held(kind, id).ok_or(NONE)?;
                if !change.learnt.is_empty() {
                    return Err("that teaches nothing");
                }
                let most = held.iter().map(|&(item, n)| (item.to_owned(), n)).collect();
                (most, when.ms + FADES_MS)
            }
            ZoneSourceKind::Growth => {
                let far = || RULES.lodes.get(by).filter(|_| RULES.below.past(id));
                let growth = RULES.growths.get(id).or_else(far).ok_or(NONE)?;
                let work = growth.by.iter().find(|b| *b == by);
                let work = work.and_then(|b| RULES.works.get(b));
                let work = work.ok_or("that is not worked so")?;
                let level = self.level(&work.skill);
                for (skill, &xp) in &change.learnt {
                    if *skill != work.skill || xp > u64::from(work.xp) {
                        return Err("that work does not teach as much");
                    }
                    if work.outgrown.is_some_and(|most| level > most) {
                        return Err("that work teaches them nothing");
                    }
                }
                let mut most = growth.most.clone();
                let times = most.values().fold(0u32, |n, m| n.saturating_add(*m));
                let same = growth.by.iter().filter_map(|b| RULES.works.get(b));
                let xp = same.filter(|w| w.skill == work.skill).map(|w| w.xp).max();
                let xp = xp.unwrap_or(0).saturating_mul(times.max(1));
                most.insert(lesson(&work.skill), xp);
                (most, when.ms + i64::from(growth.back) * 1000)
            }
            ZoneSourceKind::Contract => {
                let (job, day) = id.rsplit_once(':').ok_or(NONE)?;
                let day = number(day).ok_or(NONE)?;
                let pay = RULES.contracts.get(job).ok_or(NONE)?;
                let until = when.paid(day, springs.made_ms)?;
                if !sources::posted(day).contains(&job) {
                    return Err("that did not hang on the board that day");
                }
                (pay.most(), until)
            }
            ZoneSourceKind::Bounty => {
                let mut parts = id.split(':');
                let mut next = || parts.next().ok_or(NONE);
                let (seed, day, place) = (next()?, next()?, next()?);
                if parts.next().is_some() || number::<u32>(seed) != Some(SHARED) {
                    return Err(NONE);
                }
                let place = number::<usize>(place).and_then(|p| RULES.bounties.get(p));
                let until = when.paid(number(day).ok_or(NONE)?, springs.made_ms)?;
                (place.ok_or(NONE)?.most(), until)
            }
        };
        let source = Source {
            kind,
            id: id.to_owned(),
        };
        Ok(Offer {
            source,
            most,
            full_ms,
        })
    }

    fn fills(&mut self, now_ms: i64) {
        let since = match self.drawn.at_ms {
            0 => now_ms,
            at => at,
        };
        let ms = now_ms.saturating_sub(since).max(0).unsigned_abs();
        WORTH.refill(&mut self.drawn.worth, ms, now_ms);
        LOOSE.refill(&mut self.drawn.loose, ms, now_ms);
        LEARNT.refill(&mut self.drawn.xp, ms, now_ms);
        self.drawn.at_ms = now_ms;
    }

    /// Weighs what comes of no place the zone knows.
    fn finds(&mut self, all: &Goods) -> Result<(), &'static str> {
        let worth = self.unlaid(all);
        if LOOSE.draw(&mut self.drawn.loose, worth) && WORTH.draw(&mut self.drawn.worth, worth) {
            Ok(())
        } else {
            Err("more is found than could be by now")
        }
    }

    /// What so much is worth, but for what they had laid down.
    fn unlaid(&mut self, all: &Goods) -> u64 {
        let mut worth = 0u64;
        for (item, &count) in all {
            let again = spare(&mut self.laid, item, count);
            worth = worth.saturating_add((count - again) * u64::from(RULES.items[*item].worth));
        }
        worth
    }

    fn level(&self, skill: &str) -> usize {
        let xp = self.skills.get(skill).copied().unwrap_or(0);
        RULES.levels[skill].partition_point(|needs| *needs <= xp)
    }

    /// Weighs a work that takes something, and adds and learns what comes of it.
    fn makes(&mut self, by: &str, work: &Work, change: &mut Change) -> Result<(), &'static str> {
        let level = self.level(&work.skill);
        if level < work.level {
            return Err("they do not know that work yet");
        }
        let mut paid = self.paid.remove(by).unwrap_or_default();
        for item in work.takes.keys() {
            if let Some(&count) = change.gone.get(item.as_str()) {
                add(&mut paid.part, item, count)?;
            }
        }
        let part = |item: &str| paid.part.get(item).copied().unwrap_or(0);
        let times = (work.takes.iter())
            .map(|(item, each)| part(item) / each)
            .min()
            .unwrap_or(0);
        for (item, each) in &work.takes {
            take(&mut paid.part, item, u64::from(times) * u64::from(*each));
        }
        if !work.makes.is_empty() {
            paid.goods = paid.goods.saturating_add(times);
        }
        if work.xp > 0 {
            paid.lessons = paid.lessons.saturating_add(times);
        }

        let goods = work.times(&change.gains)?;
        let left = u64::from(paid.goods).checked_sub(goods);
        paid.goods = left.ok_or("what it is made of is not paid")? as u32;
        // Else what the shops sell could be made into more than it costs without end.
        let spent = goods.saturating_mul(worth(&work.takes, |n| u64::from(*n)));
        let more = worth(&change.gains, |n| *n).saturating_sub(spent);
        if !WORTH.draw(&mut self.drawn.worth, more) {
            return Err(OVER_MADE);
        }

        if let Some(xp) = change.learnt.remove(work.skill.as_str()) {
            // A level's grace, for one who learns something else on the way.
            if work.xp == 0 || work.outgrown.is_some_and(|most| level > most) {
                return Err("that work teaches them nothing");
            }
            let left = u64::from(paid.lessons).checked_sub(xp.div_ceil(u64::from(work.xp)));
            paid.lessons = left.ok_or("the work that teaches it is not paid")? as u32;
            add(&mut self.skills, &work.skill, xp)?;
        }
        if paid != Paid::default() {
            self.paid.insert(by.to_owned(), paid);
        }
        Ok(())
    }

    /// Gives back what was paid before for goods that are refused, as often as there is room for all of it, but for what has taught them already. Of a deed that pays itself nothing was taken.
    pub(crate) fn unpays(&mut self, deed: &ZoneDeed) {
        let (Some(work), Ok(change)) = (RULES.works.get(&deed.by), Change::of(deed)) else {
            return;
        };
        let (Ok(asked), Some(paid)) = (work.times(&change.gains), self.paid.get_mut(&deed.by))
        else {
            return;
        };
        if work.takes.keys().any(|i| change.gone.contains_key(&**i)) {
            return;
        }
        let had = |item: &str| self.have.get(item).copied().unwrap_or(0);
        let room = work
            .takes
            .iter()
            .map(|(i, each)| (u32::MAX - had(i)) / each);
        let mut times = room.fold(paid.goods, u32::min);
        times = times.min(u32::try_from(asked).unwrap_or(u32::MAX));
        if work.xp > 0 {
            times = times.min(paid.lessons);
            paid.lessons -= times;
        }
        paid.goods -= times;
        if *paid == Paid::default() {
            self.paid.remove(&deed.by);
        }
        if times > 0 {
            for (item, each) in &work.takes {
                *self.have.entry(item.clone()).or_default() += times * each;
            }
        }
    }
}

/// What a deed had of the places that are not the character's own.
#[derive(Default)]
struct Had {
    takes: Vec<Take>,
    shelved: Option<Shelved>,
    laid: Option<Heap>,
    lifted: Option<Lift>,
}

fn place(at: &Option<ZonePlace>) -> Result<Option<&At>, &'static str> {
    (at.as_ref())
        .map(|at| at.place.as_ref().ok_or(NOWHERE))
        .transpose()
}

/// What it comes to that they reach for the one thing that `moved` is.
fn reached(
    shelf: &ZoneShelf,
    ask: &zone_ask::Ask,
    moved: &Goods,
    springs: &Springs,
) -> Result<Reached, &'static str> {
    let of = &springs.shelves;
    let (who, now) = (Some(of.who), springs.when.ms);
    let reached = (of.things).reach(who, of.stands, &shelf.house, ask, now)?;
    let one = moved.len() == 1 && moved.get(reached.item.as_str()) == Some(&1);
    one.then_some(reached).ok_or("that is not what is there")
}

fn worth<K: AsRef<str>, N>(all: &BTreeMap<K, N>, count: impl Fn(&N) -> u64) -> u64 {
    all.iter().fold(0, |sum, (item, n)| {
        let each = u64::from(RULES.items[item.as_ref()].worth);
        sum.saturating_add(count(n).saturating_mul(each))
    })
}

fn shop(by: &str) -> Result<&'static Shop, &'static str> {
    RULES.shops.get(by).ok_or("nobody of that name trades")
}

/// Whether so many coins, and nothing else, change hands.
fn pays(all: &BTreeMap<&str, u64>, much: u64) -> Result<(), &'static str> {
    let coins = all.get(COIN).copied().unwrap_or(0);
    if coins == much && all.keys().all(|item| *item == COIN) {
        Ok(())
    } else {
        Err("that is not the price")
    }
}

#[cfg(test)]
mod tests {
    use kbve_proto::kbve::chuckrpg::v1::{ZoneChange, ZoneHeap, ZonePlace};
    use serde_json::json;

    use super::*;
    use crate::heaps::{Ground, Heaps, Reach, Shift, Trail};
    use crate::sources::{Own, Shared, Shelves, When, posted};
    use crate::things::{self, Stands, Things};

    const NOW: i64 = 1_800_000_000_000;

    fn deed(
        kind: ZoneDeedKind,
        by: &str,
        changes: &[(&str, i32)],
        learnt: &[(&str, u32)],
    ) -> ZoneDeed {
        ZoneDeed {
            seq: 0,
            kind: kind as i32,
            by: by.into(),
            changes: (changes.iter())
                .map(|&(item, by)| ZoneChange {
                    r#ref: item.into(),
                    by,
                })
                .collect(),
            learnt: (learnt.iter())
                .map(|&(skill, xp)| ZoneSkill {
                    skill: skill.into(),
                    xp,
                })
                .collect(),
            page: 0,
            ..Default::default()
        }
    }

    /// What there is to take from, on the 1500th day, for one made on the first.
    struct Springy {
        own: Own,
        shared: Shared,
        takes: Vec<Take>,
        things: Things,
        shelved: Vec<Shelved>,
        stands: Stands,
        heaps: Heaps,
        shifts: Vec<Shift>,
        trail: Trail,
        made_ms: i64,
        young: bool,
        hours: f64,
    }

    const TODAY: u64 = 1500;
    const DAY_MS: i64 = 1_440_000;

    impl Default for Springy {
        fn default() -> Self {
            Self {
                own: Own::default(),
                shared: Shared::default(),
                takes: Vec::new(),
                things: Things::default(),
                shelved: Vec::new(),
                stands: Stands::Nowhere,
                heaps: Heaps::default(),
                shifts: Vec::new(),
                trail: Trail::default(),
                made_ms: 0,
                young: false,
                hours: TODAY as f64 * 24.0 + 12.0,
            }
        }
    }

    impl Springy {
        fn weigh(&mut self, sheet: &mut Sheet, page: u32, deed: &ZoneDeed, ms: i64) -> Weighed {
            let hours = self.hours + (ms.saturating_sub(NOW)) as f64 / DAY_MS as f64 * 24.0;
            let mut springs = Springs {
                own: &mut self.own,
                shared: &mut self.shared,
                takes: &mut self.takes,
                shelves: Shelves {
                    things: &mut self.things,
                    who: "ann",
                    stands: self.stands,
                    shelved: &mut self.shelved,
                },
                ground: Ground {
                    heaps: &mut self.heaps,
                    whose: &("ann".to_owned(), 0),
                    young: self.young,
                    player: 1,
                    reach: Reach::By(&self.trail),
                    shifts: &mut self.shifts,
                    id: None,
                },
                made_ms: self.made_ms,
                when: When { ms, hours },
            };
            sheet.deed(page, deed, &mut springs)
        }

        /// Whether the next deed of page 1 is let through; one that is not changes nothing but the ack.
        fn gives(&mut self, sheet: &mut Sheet, mut deed: ZoneDeed, ms: i64) -> bool {
            deed.seq = sheet.ack(1) + 1;
            let was = (sheet.clone(), self.own.clone(), self.takes.len());
            let done = self.weigh(sheet, 1, &deed, ms) == Weighed::Done;
            if !done {
                let pages = sheet.pages.clone();
                assert_eq!(*sheet, Sheet { pages, ..was.0 });
                assert_eq!((&self.own, self.takes.len()), (&was.1, was.2));
            }
            done
        }
    }

    fn moved(
        source: (ZoneSourceKind, &str),
        by: &str,
        changes: &[(&str, i32)],
        learnt: &[(&str, u32)],
    ) -> ZoneDeed {
        let source = ZoneSource {
            kind: source.0.into(),
            id: source.1.into(),
        };
        ZoneDeed {
            from: Some(ZonePlace {
                place: Some(At::Source(source)),
            }),
            ..deed(ZoneDeedKind::Moved, by, changes, learnt)
        }
    }

    impl Sheet {
        /// Has had all that may be had by now.
        pub fn tires(&mut self, now_ms: i64) {
            self.fills(now_ms);
            self.drawn.worth = Pool {
                drawn: WORTH.most * HOUR_MS,
                ..Pool::default()
            };
        }

        /// Has had all but `left` of the worth that may be had by now, and has what the work takes that adds most. Returns the deeds that pay it and that have what it makes.
        pub fn overdoes(&mut self, left: u64, now_ms: i64) -> [ZoneDeed; 2] {
            let adds = |w: &Work| {
                let worth = |all: &BTreeMap<String, u32>| worth(all, |n| u64::from(*n));
                worth(&w.makes).saturating_sub(worth(&w.takes))
            };
            let works = RULES.works.iter().filter(|(_, w)| !w.takes.is_empty());
            let (by, work) = works.max_by_key(|(_, w)| adds(w)).unwrap();
            self.tires(now_ms);
            self.drawn.worth.drawn -= left * HOUR_MS;
            let needs = work.level.checked_sub(1);
            let xp = needs.map_or(0, |l| RULES.levels[&work.skill][l]);
            self.skills.insert(work.skill.clone(), xp);
            for (item, n) in &work.takes {
                *self.have.entry(item.clone()).or_default() += n;
            }
            let of = |all: &BTreeMap<String, u32>, sign: i32| {
                let changes: Vec<_> = all.iter().map(|(i, n)| (&**i, sign * *n as i32)).collect();
                deed(Made, by, &changes, &[])
            };
            [of(&work.takes, -1), of(&work.makes, 1)]
        }

        fn with(have: &[(&str, u32)]) -> Self {
            Self {
                have: have.iter().map(|&(i, n)| (i.to_owned(), n)).collect(),
                ..Self::default()
            }
        }

        fn count(&self, item: &str) -> u32 {
            self.have.get(item).copied().unwrap_or(0)
        }

        /// Weighs one that takes from nowhere.
        fn weigh(&mut self, page: u32, deed: &ZoneDeed, now: i64) -> Weighed {
            Springy::default().weigh(self, page, deed, now)
        }

        /// The next deed of page 1, which changes nothing but the ack if it is refused.
        fn next(&mut self, mut deed: ZoneDeed, now: i64) -> Weighed {
            deed.seq = self.ack(1) + 1;
            let mut was = self.clone();
            let weighed = self.weigh(1, &deed, now);
            assert_eq!(self.ack(1), deed.seq);
            if let Weighed::Refused(_) = weighed {
                was.pages = self.pages.clone();
                assert_eq!(was, *self);
            }
            weighed
        }

        fn does_all(&mut self, kind: ZoneDeedKind, by: &str, changes: &[(&str, i32)]) -> bool {
            self.next(deed(kind, by, changes, &[]), NOW) == Weighed::Done
        }

        fn learns(&mut self, by: &str, changes: &[(&str, i32)], learnt: &[(&str, u32)]) -> bool {
            let deed = deed(ZoneDeedKind::Made, by, changes, learnt);
            self.next(deed, NOW) == Weighed::Done
        }

        /// All that is had, or can be had again for nothing.
        fn worth(&self) -> u64 {
            (self.have.iter().chain(&self.laid))
                .map(|(i, n)| u64::from(RULES.items[i].worth) * u64::from(*n))
                .sum()
        }
    }

    use ZoneDeedKind::{Bought, Found, Laid, Made, Sold, Used};
    use ZoneSourceKind::{Bounty, Contract, Foe, Growth, Prop};

    #[test]
    fn a_new_character_has_the_starters_kit() {
        let sheet = Sheet::starter();
        assert_eq!(sheet.count(COIN), 250);
        assert_eq!(sheet.count("iron-sword"), 1);
        assert_eq!(sheet.wire().have.len(), sheet.have.len());
    }

    #[test]
    fn what_a_pack_had_no_room_for_is_counted_up_to_a_pack_of_it() {
        let of = |over: Value| Sheet::of_save(&serde_json::json!({ "over": over }));
        let two = of(
            serde_json::json!([{ "ref": "coin", "count": 70 }, { "ref": "no-such", "count": 1 }]),
        );
        assert_eq!(two.have, BTreeMap::from([("coin".to_owned(), 70)]));
        assert!(
            of(serde_json::json!([{ "ref": "coin", "count": u64::MAX }]))
                .have
                .is_empty()
        );
    }

    #[test]
    fn a_deed_counts_once_and_so_many_pages_are_known() {
        let mut sheet = Sheet::default();
        let mut found = deed(Found, "", &[("log", 1)], &[]);
        found.seq = 3;
        assert_eq!(sheet.weigh(7, &found, NOW), Weighed::Done);
        assert_eq!(sheet.weigh(7, &found, NOW), Weighed::Again);
        found.seq = 0;
        assert_eq!(sheet.weigh(9, &found, NOW), Weighed::Again);
        assert_eq!(sheet.count("log"), 1);
        found.seq = 1;
        for page in 100..99 + PAGES as u32 {
            sheet.weigh(page, &found, NOW);
        }
        assert_eq!((sheet.pages.len(), sheet.ack(7)), (PAGES, 3));
        // One that joins is the newest, with what was weighed of it.
        sheet.meets(7);
        sheet.meets(5);
        assert_eq!(sheet.pages[PAGES - 2..], [(7, 3), (5, 0)]);
        assert!(sheet.knows(5) && !sheet.knows(100) && sheet.knows(101));
        assert!(sheet.outlived(101) && !sheet.outlived(5) && !sheet.outlived(100));
        assert_eq!(sheet.pages.len(), PAGES);
        sheet.weigh(77, &found, NOW);
        assert!(sheet.knows(77) && !sheet.outlived(5));
    }

    #[test]
    fn a_shop_is_paid_to_the_coin() {
        let mut sheet = Sheet::with(&[(COIN, 100)]);
        assert!(!sheet.does_all(Bought, "smith", &[("arrow", 10)]));
        assert!(!sheet.does_all(Bought, "smith", &[("arrow", 10), (COIN, -9)]));
        assert!(!sheet.does_all(Bought, "innkeeper", &[("arrow", 10), (COIN, -10)]));
        assert!(!sheet.does_all(Bought, "nobody", &[("arrow", 10), (COIN, -10)]));
        assert!(!sheet.does_all(Bought, "smith", &[("chain-mail", 2), (COIN, -160)]));
        for _ in 0..2 {
            let arrows = deed(Bought, "smith", &[("arrow", 10), (COIN, -10)], &[]);
            assert_eq!(sheet.next(arrows, NOW), Weighed::Done);
        }
        assert_eq!((sheet.count("arrow"), sheet.count(COIN)), (20, 80));

        assert!(!sheet.does_all(Sold, "smith", &[("arrow", -20), (COIN, 20)]));
        assert!(!sheet.does_all(Sold, "smith", &[("arrow", -21), (COIN, 0)]));
        assert!(!sheet.does_all(Sold, "hamlet-outfitter", &[("arrow", -2), (COIN, 1)]));
        assert!(sheet.does_all(Sold, "smith", &[("arrow", -20)]));
        let part = deed(Bought, "clerk", &[("scrap-metal", 1), (COIN, -8)], &[]);
        assert_eq!(sheet.next(part, NOW), Weighed::Done);
    }

    #[test]
    fn who_was_saved_before_there_was_a_tailor_has_all_they_had_and_learns_it() {
        let save = serde_json::from_str(include_str!("before-tailoring.json")).unwrap();
        let of = |all: &[(&str, u32)]| -> BTreeMap<String, u32> {
            all.iter().map(|&(name, n)| (name.to_owned(), n)).collect()
        };
        let had = [
            ("arrow", 14),
            ("bycocket", 1),
            ("coal", 2),
            (COIN, 137),
            ("iron-sword", 1),
            ("leather", 3),
            ("leather-vest", 1),
            ("long-cloak", 1),
            ("red-jacket", 1),
            ("red-trousers", 1),
        ];
        let knew = [
            ("cooking", 44),
            ("leatherworking", 2072),
            ("mining", 260),
            ("smithing", 4100),
        ];
        let again = |sheet: &Sheet| -> Sheet {
            serde_json::from_str(&serde_json::to_string(sheet).unwrap()).unwrap()
        };
        let mut sheet = again(&Sheet::of_save(&save));
        assert_eq!((&sheet.have, &sheet.skills), (&of(&had), &of(&knew)));
        assert_eq!(sheet.level("tailoring"), 0);

        let wool = [("wool", 4), (COIN, -16)];
        assert!(sheet.does_all(Bought, "hamlet-outfitter", &wool));
        let weave = "weave-cloth";
        assert!(sheet.learns(weave, &[("wool", -2)], &[]));
        assert!(sheet.learns(weave, &[("cloth", 1)], &[("tailoring", 20)]));
        assert!(sheet.learns(weave, &[("wool", -2), ("cloth", 1)], &[("tailoring", 20)]));
        assert!(sheet.learns("darn-cloth", &[("cloth", -1)], &[("tailoring", 24)]));

        let now = again(&sheet);
        assert_eq!(now, sheet);
        let mut has = of(&had);
        has.insert("cloth".into(), 1);
        has.insert(COIN.into(), 121);
        let mut knows = of(&knew);
        knows.insert("tailoring".into(), 64);
        assert_eq!((now.have, now.skills), (has, knows));
    }

    #[test]
    fn a_find_is_told_of_once_for_each_thing_by_what_the_deed_comes_to() {
        let mut sheet = Sheet::starter();
        sheet.laid.insert("bread".into(), 2);
        let lines = [
            ("bread", 4),
            ("coin", 1),
            ("bread", 1),
            ("log", 1),
            ("bread", -2),
            ("log", -1),
        ];
        let mut found = deed(Found, "", &lines, &[]);
        found.seq = 1;
        let all = sheet.found(7, &found);
        let all: Vec<_> = all
            .iter()
            .map(|f| (f.item.as_str(), f.given, f.plain))
            .collect();
        assert_eq!(all, [("bread", 2, 1), ("coin", 0, 1)]);
        found = deed(Found, "", &[("bread", i32::MAX), ("bread", -i32::MAX)], &[]);
        found.seq = 1;
        assert_eq!(sheet.found(7, &found), []);
    }

    #[test]
    fn what_is_taken_apart_draws_what_it_gains_from_the_allowance() {
        let apart = |by: &str| by.starts_with("melt-") || by.starts_with("unpick-");
        let mut gainful = 0;
        for (by, work) in RULES.works.iter().filter(|(by, _)| apart(by)) {
            let mut sheet = Sheet::default();
            let all = RULES.levels[&work.skill].last().unwrap();
            sheet.skills.insert(work.skill.clone(), *all);
            sheet.have = work.takes.clone();
            let takes = work.takes.iter().map(|(i, n)| (i.as_str(), -(*n as i32)));
            let makes = work.makes.iter().map(|(i, n)| (i.as_str(), *n as i32));
            let deed: Vec<_> = takes.chain(makes).collect();
            let of = |all: &BTreeMap<String, u32>| worth(all, |n| u64::from(*n));
            let more = of(&work.makes).saturating_sub(of(&work.takes));

            let mut spent = sheet.clone();
            spent.drawn.worth.drawn = WORTH.most * HOUR_MS;
            spent.drawn.at_ms = NOW;
            assert_eq!(
                spent.learns(by, &deed, &[]),
                more == 0,
                "{by} with none left"
            );
            assert!(sheet.learns(by, &deed, &[]), "{by}");
            assert_eq!(sheet.drawn.worth.drawn, more * HOUR_MS, "{by}");
            assert_eq!(sheet.have, work.makes, "{by}");
            assert!(!sheet.learns(by, &deed, &[]), "{by} twice");
            gainful += usize::from(more > 0);
        }
        assert!(gainful > 0);
    }

    #[test]
    fn work_is_paid_for_once() {
        let mut sheet = Sheet::with(&[("copper-ore", 5)]);
        let smelt = "smelt-copper-bar";
        assert!(!sheet.learns(smelt, &[("copper-bar", 1)], &[]));
        assert!(!sheet.learns(smelt, &[("copper-ore", -1), ("iron-bar", 1)], &[]));
        assert!(!sheet.learns(smelt, &[("copper-ore", -1), ("copper-bar", 3)], &[]));
        assert!(!sheet.learns("smelt-iron-bar", &[("copper-ore", -1)], &[]));
        assert!(sheet.learns(
            smelt,
            &[("copper-ore", -1), ("copper-bar", 2)],
            &[("smithing", 16)]
        ));
        assert!(!sheet.learns(smelt, &[("copper-bar", 1)], &[]));
        assert!(sheet.learns(smelt, &[("copper-ore", -2)], &[]));
        assert!(sheet.learns(smelt, &[("copper-bar", 1)], &[("smithing", 8)]));
        assert!(sheet.learns(smelt, &[("copper-bar", 2)], &[]));
        assert!(!sheet.learns(smelt, &[("copper-bar", 1)], &[]));
        assert!(sheet.learns(smelt, &[], &[("smithing", 16)]));
        assert!(!sheet.learns(smelt, &[], &[("smithing", 1)]));
        assert_eq!(
            (sheet.count("copper-bar"), sheet.skills["smithing"]),
            (5, 40)
        );
        assert!(sheet.paid.is_empty());
    }

    #[test]
    fn what_was_paid_for_goods_that_are_refused_comes_back_once() {
        let mut refused = 0;
        for (by, work) in RULES.works.iter().filter(|(_, w)| !w.takes.is_empty()) {
            let worth = |all: &BTreeMap<String, u32>| worth(all, |n| u64::from(*n));
            if worth(&work.makes) <= worth(&work.takes) {
                continue;
            }
            refused += 1;
            let changes = |all: &BTreeMap<String, u32>, sign: i32| -> Vec<(String, i32)> {
                (all.iter().map(|(i, n)| (i.clone(), sign * *n as i32))).collect()
            };
            let told = |seq: u32, changes: &[(String, i32)], xp: u32| {
                let changes: Vec<_> = changes.iter().map(|(i, n)| (i.as_str(), *n)).collect();
                let learnt = [(work.skill.as_str(), xp)];
                let mut deed = deed(Made, by, &changes, &learnt);
                deed.seq = seq;
                deed
            };
            let start = work
                .level
                .checked_sub(1)
                .map_or(0, |l| RULES.levels[&work.skill][l]);
            let fresh = || {
                let mut sheet = Sheet::default();
                sheet.skills.insert(work.skill.clone(), start);
                sheet.have = work.takes.clone();
                sheet.tires(NOW);
                sheet
            };
            let (pays, made) = (changes(&work.takes, -1), changes(&work.makes, 1));
            let (skill, later) = (work.skill.as_str(), NOW + HOUR_MS as i64);

            let mut sheet = fresh();
            assert_eq!(sheet.weigh(1, &told(1, &pays, 0), NOW), Weighed::Done);
            assert!(sheet.have.is_empty(), "{by}");
            let over = told(2, &made, work.xp);
            assert_eq!(sheet.weigh(1, &over, NOW), Weighed::Refused(OVER_MADE));
            assert_eq!(sheet.have, work.takes, "{by}");
            assert!(sheet.paid.is_empty(), "{by}");
            assert_eq!(sheet.weigh(1, &told(1, &pays, 0), NOW), Weighed::Again);
            assert_eq!(sheet.weigh(1, &over, NOW), Weighed::Again);
            assert_eq!(sheet.have, work.takes, "{by}");
            assert!(!sheet.learns(by, &[], &[(skill, 1)]), "{by} teaches still");
            assert_eq!(sheet.weigh(1, &told(9, &pays, 0), later), Weighed::Done);
            let again = told(10, &made, work.xp);
            assert_eq!(sheet.weigh(1, &again, later), Weighed::Done, "{by}");
            assert_eq!(sheet.have, work.makes, "{by}");

            // Paid and refused in one deed, nothing was taken.
            let mut sheet = fresh();
            let both = [pays.clone(), made.clone()].concat();
            let both = told(1, &both, work.xp);
            assert!(matches!(sheet.weigh(1, &both, NOW), Weighed::Refused(_)));
            assert_eq!(sheet.have, work.takes, "{by}");

            // Nor what a spoiled try before it took.
            let mut sheet = fresh();
            assert_eq!(sheet.weigh(1, &told(1, &pays, 0), NOW), Weighed::Done);
            sheet.have = work.takes.clone();
            let spoiled = sheet.paid.clone();
            for seq in 2..4 {
                let both = ZoneDeed {
                    seq,
                    ..both.clone()
                };
                assert_eq!(sheet.weigh(1, &both, NOW), Weighed::Refused(OVER_MADE));
                assert_eq!(sheet.have, work.takes, "{by} gives a spoiled try back");
                assert_eq!(sheet.paid, spoiled, "{by}");
            }

            // What comes to nothing, or is none of the materials, is no payment.
            let (item, _) = work.takes.first_key_value().unwrap();
            let other = ["stick", "stone", "coin"].into_iter();
            let mut other = other.filter(|i| RULES.items.contains_key(*i));
            let other = other
                .find(|i| !work.takes.contains_key(*i) && !work.makes.contains_key(*i))
                .unwrap();
            for beside in [
                vec![(item.clone(), 1), (item.clone(), -1)],
                vec![(other.to_owned(), -1)],
            ] {
                let mut sheet = fresh();
                assert_eq!(sheet.weigh(1, &told(1, &pays, 0), NOW), Weighed::Done);
                sheet.have.insert(other.to_owned(), 1);
                let mut was = work.takes.clone();
                was.insert(other.to_owned(), 1);
                let over = told(2, &[made.clone(), beside].concat(), work.xp);
                for weighed in [Weighed::Refused(OVER_MADE), Weighed::Again] {
                    assert_eq!(sheet.weigh(1, &over, NOW), weighed, "{by}");
                    assert_eq!(sheet.have, was, "{by} with something beside it");
                    assert!(sheet.paid.is_empty(), "{by}");
                }
            }

            if work.xp == 0 {
                continue;
            }
            let mut sheet = fresh();
            assert_eq!(sheet.weigh(1, &told(1, &pays, work.xp), NOW), Weighed::Done);
            assert_eq!(
                sheet.weigh(1, &told(2, &made, 0), NOW),
                Weighed::Refused(OVER_MADE)
            );
            assert!(sheet.have.is_empty(), "{by} has taught");
            assert_eq!(sheet.weigh(1, &told(3, &made, 0), later), Weighed::Done);
            assert_eq!(sheet.have, work.makes, "{by}");
        }
        assert!(refused > 100, "{refused}");
    }

    #[test]
    fn as_many_payments_come_back_as_there_is_room_for() {
        let mut sheet = Sheet::default();
        let [pay, goods] = sheet.overdoes(0, NOW);
        let work = &RULES.works[&pay.by];
        let of = |deed: &ZoneDeed, seq: u32, times: i32| {
            let mut deed = ZoneDeed {
                seq,
                ..deed.clone()
            };
            deed.changes.iter_mut().for_each(|c| c.by *= times);
            deed
        };
        for seq in 1..4 {
            sheet.have = work.takes.clone();
            assert_eq!(sheet.weigh(1, &of(&pay, seq, 1), NOW), Weighed::Done);
        }
        let refused = |mut sheet: Sheet, times: i32| {
            let over = of(&goods, 4, times);
            assert_eq!(sheet.weigh(1, &over, NOW), Weighed::Refused(OVER_MADE));
            let left = sheet
                .paid
                .get(&pay.by)
                .map_or((0, 0), |p| (p.goods, p.lessons));
            (sheet.have, left)
        };
        let lessons = |left: u32| if work.xp > 0 { left } else { 0 };
        for asked in 1..4 {
            let back = work.takes.iter().map(|(i, n)| (i.clone(), n * asked));
            let left = 3 - asked;
            let is = (back.collect(), (left, lessons(left)));
            assert_eq!(refused(sheet.clone(), asked as i32), is);
        }
        for (item, each) in &work.takes {
            for room in 0..3 {
                let mut full = sheet.clone();
                full.have.insert(item.clone(), u32::MAX - room * each);
                let mut is = full.have.clone();
                for (i, n) in work.takes.iter().filter(|_| room > 0) {
                    *is.entry(i.clone()).or_default() += n * room;
                }
                let left = 3 - room;
                assert_eq!(
                    refused(full, 3),
                    (is, (left, lessons(left))),
                    "{item} {room}"
                );
            }
        }
    }

    #[test]
    fn mending_teaches_in_a_deed_of_its_own_once_for_each_payment() {
        for (by, work) in RULES
            .works
            .iter()
            .filter(|(_, w)| !w.takes.is_empty() && w.xp > 0)
        {
            let mut sheet = Sheet::default();
            let start = work
                .level
                .checked_sub(1)
                .map_or(0, |l| RULES.levels[&work.skill][l]);
            sheet.skills.insert(work.skill.clone(), start);
            sheet.have = work.takes.clone();
            let taught = [(work.skill.as_str(), work.xp)];
            assert!(!sheet.learns(by, &[], &taught), "{by} unpaid");
            let inputs: Vec<_> = work
                .takes
                .iter()
                .map(|(i, n)| (i.as_str(), -(*n as i32)))
                .collect();
            assert!(sheet.learns(by, &inputs, &[]), "{by} paid");
            assert!(sheet.learns(by, &[], &taught), "{by} taught");
            assert!(
                !sheet.learns(by, &[], &[(work.skill.as_str(), 1)]),
                "{by} twice"
            );
        }
    }

    #[test]
    fn work_that_takes_nothing_teaches_and_gives_by_the_allowance() {
        for (by, work) in RULES.works.iter().filter(|(_, w)| w.takes.is_empty()) {
            let mut sheet = Sheet::with(&[("carrot", 1)]);
            let mut made: Vec<_> = work
                .makes
                .iter()
                .map(|(i, n)| (i.as_str(), *n as i32))
                .collect();
            made.push(("carrot", -1));
            assert!(
                sheet.learns(by, &made, &[(work.skill.as_str(), work.xp)]),
                "{by}"
            );
            assert!(
                sheet.learns(by, &[], &[(work.skill.as_str(), work.xp)]),
                "{by} alone"
            );
        }
        let mut sheet = Sheet::default();
        assert!(!sheet.learns("gather-crystal-ore", &[("diamond", 1000)], &[]));
        assert!(!sheet.learns("reap-crop", &[], &[("farming", u32::MAX)]));
    }

    #[test]
    fn what_is_laid_down_is_found_again_for_nothing() {
        let mut sheet = Sheet::with(&[("diamond", 1000), ("gold-bar", 9)]);
        assert!(!sheet.does_all(Found, "", &[("diamond", 1000)]));
        assert!(sheet.does_all(Laid, "", &[("diamond", -1000)]));
        assert!(!sheet.does_all(Laid, "", &[("diamond", -1)]));
        assert!(sheet.does_all(Found, "", &[("diamond", 1000)]));
        assert!(!sheet.does_all(Found, "", &[("diamond", 1000)]));
        assert!(sheet.does_all(Used, "", &[("gold-bar", -9)]));
        assert!(sheet.does_all(Found, "", &[(COIN, 900)]));
        assert_eq!(sheet.drawn.worth.drawn, 0);
    }

    /// A deed that names a pile, of `page`, for each thing it lays, finds or has lost.
    fn names(kind: ZoneDeedKind, by: i32, all: &[(u32, &Loose)]) -> ZoneDeed {
        let changes: Vec<_> = (all.iter())
            .map(|(_, l)| (l.item.as_str(), by * l.count as i32))
            .collect();
        let changes = if by == 0 { &[][..] } else { &changes[..] };
        let pile = |&(number, l): &(u32, &Loose)| ZonePile {
            page: 7,
            number,
            items: vec![l.wire(0)],
        };
        ZoneDeed {
            piles: all.iter().map(pile).collect(),
            ..deed(kind, "", changes, &[])
        }
    }

    fn many(item: &str, count: u32) -> Loose {
        Loose {
            item: item.into(),
            count,
            ..Loose::default()
        }
    }

    impl Sheet {
        fn piled(&mut self, kind: ZoneDeedKind, by: i32, all: &[(u32, &Loose)]) -> bool {
            self.next(names(kind, by, all), NOW) == Weighed::Done
        }
    }

    #[test]
    fn what_is_on_a_pile_is_had_again_once_and_for_nothing() {
        let mut sheet = Sheet::with(&[("diamond", 1000)]);
        let (all, some) = (many("diamond", 1000), many("diamond", 400));
        assert!(sheet.piled(Laid, -1, &[(1, &all)]));
        assert!(!sheet.does_all(Found, "", &[("diamond", 1000)]), "by worth");
        assert!(!sheet.piled(Found, 1, &[(2, &some)]), "there is no such");
        assert!(sheet.piled(Found, 1, &[(1, &some)]));
        assert!(!sheet.piled(Found, 1, &[(1, &all)]), "not as much");
        assert_eq!(sheet.count("diamond"), 400);
        assert!(sheet.piled(Found, 1, &[(1, &many("diamond", 600))]));
        assert!(!sheet.piled(Found, 1, &[(1, &many("diamond", 1))]));
        assert_eq!(
            (sheet.count("diamond"), &sheet.piles),
            (1000, &Some(vec![]))
        );
        assert_eq!((sheet.drawn.worth.drawn, sheet.laid.len()), (0, 0));
    }

    #[test]
    fn a_plain_find_leaves_the_piles_alone_and_the_rest_that_is_laid_has_no_name() {
        let mut sheet = Sheet::with(&[("diamond", 9)]);
        let mut deed = names(Laid, -1, &[(1, &many("diamond", 5))]);
        deed.changes[0].by = -9;
        assert_eq!(sheet.next(deed, NOW), Weighed::Done);
        assert_eq!(sheet.laid.get("diamond"), Some(&4));
        assert!(sheet.does_all(Found, "", &[("diamond", 5)]));
        assert_eq!(sheet.laid.get("diamond"), None);
        assert!(sheet.piled(Found, 1, &[(1, &many("diamond", 5))]));
        let mut deed = names(Laid, -1, &[(1, &many("diamond", 5))]);
        deed.changes[0].by = -4;
        assert!(matches!(sheet.next(deed, NOW), Weighed::Refused(_)));
        assert_eq!(sheet.count("diamond"), 10);
    }

    #[test]
    fn what_a_page_from_before_laid_is_found_by_the_name_that_page_had_for_it() {
        let mut sheet = Sheet::with(&[("diamond", 3)]);
        assert!(sheet.does_all(Laid, "", &[("diamond", -3)]));
        assert!(!sheet.piled(Used, 0, &[(4, &many("diamond", 2))]));
        assert!(sheet.piled(Found, 1, &[(4, &many("diamond", 2))]));
        assert!(!sheet.piled(Found, 1, &[(4, &many("diamond", 2))]));
        assert_eq!(
            (sheet.count("diamond"), sheet.laid.get("diamond")),
            (2, Some(&1))
        );
        assert_eq!(sheet.drawn.worth.drawn, 0);
    }

    #[test]
    fn a_pile_gives_what_is_most_like_it_and_arrows_may_have_broken_there() {
        let sword = |wear, sigil: Option<&str>| Loose {
            wear,
            sigil: sigil.map(Into::into),
            ..many("iron-sword", 1)
        };
        let (plain, best) = (sword(3, None), sword(4, Some("sigil-of-the-edge")));
        let mut sheet = Sheet::with(&[("iron-sword", 2), ("arrow", 3)]);
        assert!(sheet.piled(Laid, -1, &[(1, &plain), (1, &best)]));
        assert_eq!(sheet.wire().piles[0].items.len(), 2);
        assert!(sheet.piled(Found, 1, &[(1, &best)]));
        assert_eq!(sheet.piles.as_ref().unwrap()[0].items, [plain]);
        assert!(sheet.piled(Laid, -1, &[(2, &many("arrow", 3))]));
        assert!(sheet.piled(Found, 1, &[(2, &many("broken-arrow", 1))]));
        assert!(sheet.piled(Found, 1, &[(2, &many("arrow", 2))]));
        assert!(!sheet.piled(Found, 1, &[(2, &many("broken-arrow", 1))]));
        assert!(sheet.piled(Laid, -1, &[(3, &many("broken-arrow", 1))]));
        assert!(
            !sheet.piled(Found, 1, &[(3, &many("arrow", 1))]),
            "none is whole again"
        );
    }

    #[test]
    fn what_is_lost_off_a_pile_is_no_more_and_no_other_deed_names_one() {
        let mut sheet = Sheet::with(&[("arrow", 9)]);
        assert!(sheet.piled(Laid, -1, &[(1, &many("arrow", 9))]));
        assert!(sheet.piled(Used, 0, &[(1, &many("arrow", 4))]));
        assert!(!sheet.piled(Used, 0, &[(1, &many("arrow", 6))]));
        assert!(!sheet.piled(Used, -1, &[(1, &many("arrow", 1))]));
        assert!(!sheet.piled(ZoneDeedKind::Moved, 1, &[(1, &many("arrow", 1))]));
        for (page, number, item) in [(0, 1, "arrow"), (7, 0, "arrow"), (7, 1, "no-such")] {
            let mut deed = names(Found, 1, &[(1, &many("arrow", 1))]);
            deed.piles[0].page = page;
            deed.piles[0].number = number;
            deed.piles[0].items[0].item.as_mut().unwrap().item_ref = item.into();
            assert!(matches!(sheet.next(deed, NOW), Weighed::Refused(_)));
        }
        let mut deed = names(Found, 1, &[(1, &many("arrow", 1))]);
        deed.changes[0].by = 2;
        assert!(matches!(sheet.next(deed, NOW), Weighed::Refused(_)));
        assert_eq!(sheet.count("arrow"), 0);
        assert!(sheet.piled(Found, 1, &[(1, &many("arrow", 5))]));
    }

    #[test]
    fn past_the_most_piles_nothing_is_laid_and_none_is_forgotten() {
        let mut sheet = Sheet::with(&[("arrow", 1000)]);
        for n in 1..=PILED as u32 {
            assert!(sheet.piled(Laid, -1, &[(n, &many("arrow", 1))]));
        }
        let had = sheet.count("arrow");
        assert!(!sheet.piled(Laid, -1, &[(9000, &many("arrow", 1))]));
        assert!(
            sheet.piled(Laid, -1, &[(1, &many("arrow", 1))]),
            "added to one there"
        );
        assert_eq!(sheet.count("arrow"), had - 1);
        assert!(sheet.piled(Found, 1, &[(1, &many("arrow", 2))]));
        assert!(sheet.piled(Laid, -1, &[(9000, &many("arrow", 1))]));
        let one = many("arrow", 1);
        let many = vec![(2, &one); PARTS + 1];
        assert!(!sheet.piled(Found, 1, &many));
    }

    #[test]
    fn a_sheet_from_before_gives_the_piles_of_its_save_their_names_once() {
        let save = json!({
            "drops": [
                { "ref": "bread", "count": 3, "pile": "7.1", "at": {} },
                { "ref": "bread", "pile": "7.2", "at": {} },
                { "ref": "coin", "count": 5, "at": {} },
                { "ref": "diamond", "count": 2, "pile": "7.3", "at": {} },
            ],
            "outside": { "drops": [{ "ref": "iron-sword", "pile": "7.4", "wear": 4.4, "sigil": "sigil-of-the-edge", "at": {} }] },
            "aside": { "drops": [{ "ref": "broken-arrow", "pile": "7.5", "at": {} }, { "ref": "arrow", "pile": "x", "at": {} }] },
        });
        let mut sheet = Sheet::default();
        let laid = [
            ("bread", 3),
            ("coin", 9),
            ("diamond", 1),
            ("iron-sword", 1),
            ("arrow", 2),
        ];
        sheet.laid = laid.map(|(i, n)| (i.to_owned(), n)).into();
        sheet.names(&save);
        let named = |p: &Pile| (p.number, p.items[0].item.clone(), p.items[0].count);
        let piles: Vec<_> = sheet.piles.iter().flatten().map(named).collect();
        let is = |n, item: &str, count| (n, item.to_owned(), count);
        // Only as many are named as were laid.
        let all = [
            is(1, "bread", 3),
            is(3, "diamond", 1),
            is(4, "iron-sword", 1),
            is(5, "broken-arrow", 1),
        ];
        assert_eq!(piles, all);
        let sword = &sheet.piles.as_ref().unwrap()[2].items[0];
        assert_eq!(
            (sword.wear, sword.sigil.as_deref()),
            (4, Some("sigil-of-the-edge"))
        );
        let left = [("arrow", 1), ("coin", 9)];
        assert_eq!(sheet.laid, left.map(|(i, n)| (i.to_owned(), n)).into());
        let before = sheet.clone();
        sheet.names(&save);
        assert_eq!(sheet, before);
        assert_eq!(Sheet::starter().piles, Some(vec![]));
        let read: Sheet = serde_json::from_str(&serde_json::to_string(&sheet).unwrap()).unwrap();
        assert_eq!(read, sheet);
    }

    /// A save may name more than the sheet has as laid.
    #[test]
    fn a_second_one_that_a_save_has_lying_there_is_given_no_name() {
        let mut sheet = Sheet::with(&[("bread", 3)]);
        sheet.piles = None;
        let one = json!({ "ref": "bread", "pile": "7.1", "at": {} });
        sheet.names(&json!({ "outside": { "drops": [one, one, one] } }));
        assert_eq!((sheet.count("bread"), &sheet.piles), (3, &Some(vec![])));
        assert!(!sheet.piled(Found, 1, &[(1, &many("bread", 1))]));
    }

    #[test]
    fn what_a_first_save_has_under_a_name_is_theirs_up_to_what_may_be_found_at_once() {
        let of = |count: u32| {
            let one = json!({ "ref": "diamond", "count": count, "pile": "7.1", "at": {} });
            Sheet::of_save(&json!({ "drops": [one] })).piles.unwrap()
        };
        assert_eq!(of(3)[0].items, [many("diamond", 3)]);
        assert_eq!(of(1_000_000), []);
    }

    #[test]
    fn a_pack_full_of_gold_bars_or_quivers_can_be_opened_one_after_another() {
        for (packed, within) in [("gold-bar", COIN), ("quiver", "arrow")] {
            let full = RULES.cells + 20;
            let mut sheet = Sheet::with(&[(packed, full)]);
            for _ in 0..full {
                assert!(sheet.does_all(Found, "", &[(within, 100)]));
                assert!(sheet.does_all(Used, "", &[(packed, -1)]));
            }
            assert_eq!(sheet.count(within), full * 100);
            assert_eq!(sheet.drawn.worth.drawn, 100 * HOUR_MS);
            let mut sheet = Sheet::with(&[(packed, full)]);
            assert!(sheet.does_all(Found, "", &[(within, full as i32 * 100)]));
            assert!(sheet.does_all(Used, "", &[(packed, -(full as i32))]));
        }
    }

    #[test]
    fn ash_is_paid_for_and_teaches_by_the_coal() {
        let breaks = "break-down-gear";
        let mut sheet = Sheet::with(&[("coal", 1), ("leather-vest", 1)]);
        assert!(sheet.learns(breaks, &[("coal", -1)], &[]));
        assert!(sheet.does_all(Used, "", &[("leather-vest", -1)]));
        assert!(sheet.learns(breaks, &[("rune-ash", 2)], &[("enchanting", 50)]));
        let ash = u64::from(RULES.items["rune-ash"].worth);
        let coal = u64::from(RULES.items["coal"].worth);
        assert_eq!(sheet.drawn.worth.drawn, (2 * ash - coal) * HOUR_MS);
        assert!(!sheet.learns(breaks, &[("rune-ash", 1)], &[]));
        assert!(!sheet.learns(breaks, &[], &[("enchanting", 1)]));
        assert!(!sheet.learns(breaks, &[("rune-ash", 100_000)], &[]));
        assert!(!sheet.learns(breaks, &[("diamond", 1)], &[]));
    }

    #[test]
    fn a_pack_filled_in_one_go_is_let_through() {
        let mut sheet = Sheet::default();
        let all: Vec<_> = (RULES.items.iter())
            .filter(|(_, i)| i.stack == 1 && i.worth <= 200)
            .map(|(item, _)| (item.as_str(), 1))
            .collect();
        assert!(all.len() > 60 && sheet.does_all(Found, "", &all));
    }

    #[test]
    fn the_allowance_comes_back_with_time_and_never_by_a_clock_set_back() {
        let mut sheet = Sheet::default();
        let most_now = LOOSE.most as i32;
        let most = |n: i32| deed(Found, "", &[(COIN, n)], &[]);
        assert_eq!(sheet.next(most(most_now), NOW), Weighed::Done);
        let hour = HOUR_MS as i64;
        for at in [NOW, NOW - hour, i64::MIN, NOW - hour] {
            sheet.drawn.at_ms = NOW;
            assert_ne!(sheet.next(most(1), at), Weighed::Done, "{at}");
        }
        assert_ne!(sheet.next(most(5001), NOW + hour / 2), Weighed::Done);
        assert_eq!(sheet.next(most(5000), NOW + hour / 2), Weighed::Done);
        assert_ne!(sheet.next(most(1), NOW + hour / 2), Weighed::Done);
        assert_eq!(sheet.next(most(most_now), i64::MAX), Weighed::Done);
    }

    #[test]
    fn after_a_time_away_there_is_more_for_a_while_and_deeds_do_not_keep_it() {
        const HOUR: i64 = HOUR_MS as i64;
        let coins = |n: i32| deed(Found, "", &[(COIN, n)], &[]);
        let full = LOOSE.most as i32;
        let after = |ms: i64| {
            let mut sheet = Sheet::default();
            assert!(sheet.does_all(Found, "", &[]));
            assert_eq!(sheet.next(coins(1), NOW + ms), Weighed::Done);
            sheet
        };
        for (hours, more) in [(0, 0), (1, 10_000), (8, 80_000), (100, 80_000)] {
            let (mut sheet, now) = (after(hours * HOUR), NOW + hours * HOUR);
            // Many deeds one after another, as a page sends them.
            for n in 0..(full + more) / 1000 - 1 {
                let at = now + i64::from(n) * 100;
                assert_eq!(sheet.next(coins(1000), at), Weighed::Done);
            }
            assert_ne!(sheet.next(coins(1500), now + 26_000), Weighed::Done);
        }
        // What was drawn before comes back first.
        let mut sheet = Sheet::default();
        assert!(sheet.does_all(Found, "", &[(COIN, full)]));
        assert_ne!(sheet.next(coins(10_001), NOW + HOUR), Weighed::Done);
        assert_eq!(sheet.next(coins(10_000), NOW + HOUR), Weighed::Done);

        let mut sheet = after(8 * HOUR);
        let mut now = NOW + 8 * HOUR;
        for _ in 0..11 {
            now += 60_000;
            assert_eq!(sheet.next(coins(1), now), Weighed::Done);
        }
        assert_ne!(sheet.next(coins(full + 1000), now), Weighed::Done);
        let taught = |xp| deed(Found, "", &[], &[("mining", xp)]);
        assert_ne!(sheet.next(taught(61_000), now), Weighed::Done);
        now += 2 * HOUR;
        assert_eq!(sheet.next(taught(120_000), now), Weighed::Done);
    }

    #[test]
    fn what_is_bought_and_made_into_more_is_drawn_from_what_may_be_found() {
        let most = |item: &str| {
            let pays = |s: &Shop| s.pays.get(item).copied().unwrap_or(0);
            RULES.shops.values().map(pays).max().unwrap()
        };
        for (by, work) in RULES.works.iter().filter(|(_, w)| !w.takes.is_empty()) {
            let mut sheet = Sheet::default();
            let all = RULES.levels[&work.skill].last().unwrap();
            sheet.skills.insert(work.skill.clone(), *all);
            sheet.have = work
                .takes
                .keys()
                .map(|i| (i.clone(), u32::MAX / 2))
                .collect();
            let begun = sheet.worth();
            for times in [1, 10, 1000, 100_000, 100_000] {
                let takes = work
                    .takes
                    .iter()
                    .map(|(i, n)| (i.as_str(), -times * *n as i32));
                let makes = work
                    .makes
                    .iter()
                    .map(|(i, n)| (i.as_str(), times * *n as i32));
                sheet.does_all(Made, by, &takes.chain(makes).collect::<Vec<_>>());
                assert!(sheet.worth() <= begun + WORTH.most, "{by}");
            }
            for item in work.makes.keys() {
                assert!(most(item) <= RULES.items[item].worth, "{item}");
            }
        }
    }

    #[test]
    fn nonsense_is_refused() {
        let mut sheet = Sheet::starter();
        assert!(!sheet.does_all(Used, "", &[(COIN, i32::MIN), (COIN, i32::MIN)]));
        assert!(!sheet.does_all(Used, "", &[(COIN, -200), (COIN, -51)]));
        assert!(!sheet.does_all(Used, "", &[(COIN, 1)]));
        assert!(!sheet.does_all(Laid, "", &[(COIN, 1)]));
        assert!(!sheet.does_all(Found, "", &[(COIN, -1), ("log", 1)]));
        assert!(!sheet.does_all(Found, "", &[("moon", 1)]));
        assert!(!sheet.does_all(Found, "", &[(COIN, i32::MAX), (COIN, i32::MAX)]));
        assert!(!sheet.does_all(Found, "", &vec![(COIN, 1); 9000]));
        assert!(!sheet.does_all(Made, "conjure", &[]));
        assert!(!sheet.does_all(ZoneDeedKind::Unspecified, "", &[]));
        let mut unknown = deed(Found, "", &[(COIN, 1)], &[]);
        unknown.kind = 99;
        assert_ne!(sheet.next(unknown, NOW), Weighed::Done);
        let teaches = deed(
            Used,
            "",
            &[],
            &[("smithing", u32::MAX), ("smithing", u32::MAX)],
        );
        assert_ne!(sheet.next(teaches, NOW), Weighed::Done);
        assert_ne!(
            sheet.next(deed(Found, "", &[], &[("napping", 1)]), NOW),
            Weighed::Done
        );
        assert!(sheet.does_all(Found, "", &[]));
        assert_eq!(sheet.have, Sheet::starter().have);
        sheet.feels(&ZoneVitals {
            health: f32::NAN,
            energy: 1.0,
            mana: 1.0,
        });
        assert_eq!(sheet.vitals, None);
        sheet.feels(&ZoneVitals {
            health: -5.0,
            energy: 1e30,
            mana: 1.0,
        });
        assert_eq!(
            sheet.vitals,
            Some(Vitals {
                health: 0.0,
                energy: VIGOUR,
                mana: 1.0
            })
        );
    }

    #[test]
    fn a_save_is_held_to_what_a_pack_holds() {
        let item = |name: &str, count: f64| json!({ "item": { "item_ref": name, "count": count }, "x": 0, "y": 0 });
        let mut placed = vec![
            item("coin", 1e300),
            item("moon", 1.0),
            item("log", -4.0),
            json!(null),
            item("coin", 7.0),
        ];
        placed.extend(vec![item("diamond", 9.0); 500]);
        let worn: serde_json::Map<_, _> = (0..40)
            .map(|n| {
                (
                    format!("ring_{n}"),
                    json!({ "item_ref": "pack", "count": 5 }),
                )
            })
            .collect();
        let save = json!({
            "health": 60.5, "energy": 40,
            "kept": { "grids": { "pack": { "placed": placed } }, "worn": { "by_slot": worn } },
            "skills": { "mining": 1e12, "smithing": 120.5, "napping": 4, "farming": -3, "cooking": "x" },
            "outside": { "at": { "x": 12.5, "z": -30, "yaw": 1.5 } },
        });
        let sheet = Sheet::of_save(&save);
        assert_eq!(sheet.count("coin"), 57);
        assert_eq!(sheet.count("diamond"), 78 * 8);
        assert_eq!(sheet.count("pack"), WORN as u32);
        assert_eq!(sheet.have.len(), 3);
        assert_eq!(Some(&sheet.skills["mining"]), RULES.levels["mining"].last());
        assert_eq!((sheet.skills["smithing"], sheet.skills.len()), (120, 2));
        assert_eq!(
            sheet.vitals,
            Some(Vitals {
                health: 60.5,
                energy: 40.0,
                mana: VIGOUR
            })
        );
        assert_eq!(sheet.place.unwrap().foot, [12.5, 0.0, -30.0]);
        for (y, kept) in [(json!(6.5), 6.5), (json!(1e99), 0.0), (json!("up"), 0.0)] {
            let up = json!({ "outside": { "at": { "x": 1, "y": y, "z": 2 } } });
            assert_eq!(Sheet::of_save(&up).place.unwrap().foot, [1.0, kept, 2.0]);
        }
        for odd in [
            json!(null),
            json!([]),
            json!({ "kept": 4, "skills": [], "outside": { "at": { "x": 1e99, "z": 0 } } }),
        ] {
            let bags = Sheet::starter().bags;
            let none = Sheet {
                bags,
                piles: Some(vec![]),
                ..Sheet::default()
            };
            assert_eq!(Sheet::of_save(&odd), none);
        }
    }

    #[test]
    fn it_is_kept_as_it_was() {
        let mut sheet = Sheet::starter();
        sheet.does_all(Laid, "", &[(COIN, -5)]);
        sheet.does_all(Found, "", &[("copper-ore", 1)]);
        sheet.learns("smelt-copper-bar", &[("copper-ore", -1)], &[]);
        let kept = serde_json::to_string(&sheet).unwrap();
        assert_eq!(serde_json::from_str::<Sheet>(&kept).unwrap(), sheet);
        assert_eq!(
            serde_json::from_str::<Sheet>("{}").unwrap(),
            Sheet::default()
        );
    }

    #[test]
    fn a_chest_or_one_of_the_dead_gives_what_is_in_it_once_whoever_asks() {
        for kind in [Prop, Foe] {
            let id = sources::all(kind).next().unwrap();
            let held = sources::held(kind, id).unwrap();
            let all: Vec<_> = held.iter().map(|&(i, n)| (i, n as i32)).collect();
            let mut at = Springy::default();
            let (mut ann, mut bob) = (Sheet::default(), Sheet::default());
            let (item, most) = all[0];
            let one = |n| moved((kind, id), "", &[(item, n)], &[]);
            assert!(!at.gives(&mut ann, one(most + 1), NOW));
            assert!(!at.gives(&mut ann, one(i32::MAX), NOW));
            assert!(at.gives(&mut ann, one(1), NOW));
            assert!(!at.gives(&mut bob, one(most), NOW), "one is gone");
            let mut rest = all.clone();
            rest[0].1 -= 1;
            rest.retain(|r| r.1 > 0);
            if !rest.is_empty() {
                assert!(at.gives(&mut bob, moved((kind, id), "", &rest, &[]), NOW));
            }
            for sheet in [&mut ann, &mut bob] {
                assert!(!at.gives(sheet, one(1), NOW + DAY_MS));
            }
            for &(item, n) in &all {
                assert_eq!(ann.count(item) + bob.count(item), n as u32);
            }
        }
    }

    /// All that is in every prop and foe, each in one deed with its worth.
    fn hoard() -> impl Iterator<Item = (ZoneDeed, u64)> {
        let of = |kind| sources::all(kind).map(move |id| (kind, id));
        of(Prop).chain(of(Foe)).map(|(kind, id)| {
            let has = sources::held(kind, id).unwrap();
            let all: Vec<_> = has.iter().map(|&(i, n)| (i, n as i32)).collect();
            let each = |&(i, n): &(&str, u32)| u64::from(RULES.items[i].worth) * u64::from(n);
            (moved((kind, id), "", &all, &[]), has.iter().map(each).sum())
        })
    }

    #[test]
    fn who_claims_every_chest_in_one_go_is_stopped_by_the_allowance() {
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        let (mut had, mut all) = (0, 0);
        for (mut deed, worth) in hoard() {
            deed.seq = sheet.ack(1) + 1;
            all += worth;
            match at.weigh(&mut sheet, 1, &deed, NOW) {
                Weighed::Done => had += worth,
                refused => assert_eq!(refused, Weighed::Refused(OVER_WORTH)),
            }
        }
        assert!(all > 20 * WORTH.most, "{all}");
        assert!(had <= WORTH.most && had > WORTH.most * 9 / 10, "{had}");
    }

    #[test]
    fn who_empties_one_after_another_as_fast_as_the_richest_caves_yield_is_not() {
        const RICHEST: u64 = 25_000;
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        let mut had = 0;
        for (mut deed, worth) in hoard() {
            deed.seq = sheet.ack(1) + 1;
            had += worth;
            let now = NOW + (had * HOUR_MS / RICHEST) as i64;
            assert_eq!(at.weigh(&mut sheet, 1, &deed, now), Weighed::Done);
        }
        assert!(had > 20 * WORTH.most);
    }

    #[test]
    fn who_claims_every_growth_in_one_go_is_stopped_by_both_allowances() {
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        let (mut worths, mut learnt, mut over) = (0, 0, [false; 2]);
        for (id, growth) in &RULES.growths {
            let work = &RULES.works[&growth.by[0]];
            let gains: Vec<_> = (growth.most.iter())
                .map(|(i, &n)| (i.as_str(), n as i32))
                .collect();
            let xp = [(work.skill.as_str(), work.xp)];
            let taught = &xp[..usize::from(work.xp > 0 && work.outgrown.is_none())];
            let lessons = growth.most.values().sum::<u32>() as usize;
            let lessons = std::iter::repeat_n((&[][..], taught), lessons);
            for (gains, learnt_by) in lessons.chain([(&gains[..], &[][..])]) {
                if gains.is_empty() && learnt_by.is_empty() {
                    continue;
                }
                let mut deed = moved((Growth, id), &growth.by[0], gains, learnt_by);
                deed.seq = sheet.ack(1) + 1;
                match at.weigh(&mut sheet, 1, &deed, NOW) {
                    Weighed::Done => {
                        worths += (gains.iter())
                            .map(|(i, n)| u64::from(RULES.items[*i].worth) * *n as u64)
                            .sum::<u64>();
                        learnt += learnt_by.iter().map(|l| u64::from(l.1)).sum::<u64>();
                    }
                    Weighed::Refused(OVER_WORTH) => over[0] = true,
                    refused => {
                        assert_eq!(refused, Weighed::Refused(OVER_XP));
                        over[1] = true;
                    }
                }
            }
        }
        assert!(
            worths <= WORTH.most && learnt <= LEARNT.most,
            "{worths} {learnt}"
        );
        assert_eq!(over, [true; 2]);
    }

    #[test]
    fn what_is_in_no_place_the_zone_knows_is_not_moved() {
        let mut at = Springy::default();
        let mut sheet = Sheet::with(&[("log", 5)]);
        let id = sources::all(Prop).next().unwrap();
        let (item, _) = sources::held(Prop, id).unwrap()[0];
        let take = |source| moved(source, "", &[(item, 1)], &[]);
        let other = |kind| {
            let held = sources::held(kind, id);
            assert!(held.is_none(), "{id}");
            take((kind, id))
        };
        let good = take((Prop, id));
        let bag = |name: &str| ZonePlace {
            place: Some(At::Bag(name.into())),
        };
        for bad in [
            take((Prop, "99999,99999,0")),
            take((Prop, "")),
            take((Prop, &format!("{id} "))),
            other(Foe),
            other(Growth),
            other(Contract),
            other(Bounty),
            other(ZoneSourceKind::Unspecified),
            ZoneDeed {
                from: None,
                ..good.clone()
            },
            ZoneDeed {
                from: Some(ZonePlace::default()),
                ..good.clone()
            },
            ZoneDeed {
                from: Some(bag("horse")),
                ..good.clone()
            },
            ZoneDeed {
                to: Some(bag("horse")),
                ..good.clone()
            },
            ZoneDeed {
                to: Some(ZonePlace::default()),
                ..good.clone()
            },
            ZoneDeed {
                heap: Some(ZoneHeap::default()),
                ..good.clone()
            },
            ZoneDeed {
                by: "smith".into(),
                ..good.clone()
            },
            moved((Prop, id), "", &[(item, 1)], &[("mining", 1)]),
            moved((Prop, id), "", &[(item, 1), ("log", -1)], &[]),
            moved((Prop, id), "", &[(item, 2), (item, -1)], &[]),
            moved((Prop, id), "", &[(item, 1), (item, 0)], &[]),
            moved((Prop, id), "", &[(item, 1), ("moon", 1)], &[]),
            moved((Prop, id), "", &[], &[]),
            ZoneDeed {
                kind: Used.into(),
                from: Some(bag("horse")),
                ..deed(Used, "", &[("log", -1)], &[])
            },
            ZoneDeed {
                to: Some(bag("horse")),
                ..deed(Laid, "", &[("log", -1)], &[])
            },
        ] {
            assert!(!at.gives(&mut sheet, bad.clone(), NOW), "{bad:?}");
        }
        assert!(at.gives(&mut sheet, good, NOW));
    }

    fn bag(name: &str) -> Option<ZonePlace> {
        Some(ZonePlace {
            place: Some(At::Bag(name.into())),
        })
    }

    fn shelf(house: &str, at: zone_shelf::At) -> Option<ZonePlace> {
        Some(ZonePlace {
            place: Some(At::Shelf(ZoneShelf {
                house: house.into(),
                at: Some(at),
            })),
        })
    }

    /// Moves something `from` one place `to` another, where None is with the player.
    fn between(
        from: Option<ZonePlace>,
        to: Option<ZonePlace>,
        changes: &[(&str, i32)],
    ) -> ZoneDeed {
        ZoneDeed {
            from,
            to,
            ..deed(ZoneDeedKind::Moved, "", changes, &[])
        }
    }

    impl Sheet {
        fn within(&self, name: &str) -> Vec<(&str, u32)> {
            let has = &self.bags.as_ref().unwrap()[name];
            has.iter().map(|(item, n)| (item.as_str(), *n)).collect()
        }

        /// How many of it there are, wherever they are.
        fn everywhere(&self, item: &str) -> u32 {
            let bags = self.bags.iter().flat_map(|b| b.values());
            let all = bags.chain([&self.have, &self.laid]);
            all.filter_map(|c| c.get(item)).sum()
        }
    }

    const ALLY: &str = "ally 0";
    const HORSE: &str = "saddle:0";

    #[test]
    fn each_bag_begins_with_its_first_gear_and_has_room_for_a_grid_of_more() {
        let sheet = Sheet::starter();
        assert_eq!(sheet.bags.as_ref().unwrap().len(), RULES.bags.len());
        for (name, bag) in &RULES.bags {
            assert_eq!(sheet.bags.as_ref().unwrap()[name], bag.first);
            assert!(!bag.first.is_empty() && bag.fits(&bag.first), "{name}");
            // What the page has room for: a grid that is full of piles, beside what is worn.
            for (item, row) in RULES.items.iter().filter(|(_, row)| row.cells == 1) {
                let mut has = bag.first.clone();
                let carried = bag.first.keys().filter(|i| i.as_str() == DEED).count() as u32;
                let more = (bag.cells - carried * RULES.items[DEED].cells) * row.stack;
                _ = add(&mut has, item, more.into());
                assert!(bag.fits(&has), "{name} {item}");
                _ = add(&mut has, item, (row.stack * (bag.worn as u32 + 1)).into());
                assert!(!bag.fits(&has), "{name} {item}");
            }
        }
        assert_eq!(sheet.wire().bags.len(), RULES.bags.len());
        let none = Sheet::default();
        assert!(none.wire().bags.is_empty());
        assert!(!serde_json::to_string(&none).unwrap().contains("bags"));
    }

    #[test]
    fn what_is_in_a_bag_is_there_and_nowhere_else() {
        let mut at = Springy::default();
        let mut sheet = Sheet::starter();
        sheet.have.insert("arrow".into(), 30);
        let coins = sheet.count(COIN);
        let puts = |by| between(None, bag(ALLY), &[("arrow", by)]);
        let gets = |by| between(bag(ALLY), None, &[("arrow", by)]);
        let before = sheet.drawn.clone();
        for bad in [
            puts(31),
            puts(-1),
            puts(0),
            puts(i32::MAX),
            gets(1),
            gets(-1),
            between(None, bag(ALLY), &[]),
            between(None, bag(ALLY), &[("arrow", 1), (COIN, -1)]),
            between(None, bag(ALLY), &[("arrow", 1), ("moon", 1)]),
            between(None, bag("ally 9"), &[("arrow", 1)]),
            between(None, bag(""), &[("arrow", 1)]),
            between(bag("ally 9"), None, &[("iron-sword", 1)]),
            between(bag(ALLY), bag(ALLY), &[("iron-sword", 1)]),
            between(bag(ALLY), bag("ally 9"), &[("iron-sword", 1)]),
            between(bag(ALLY), None, &[("iron-sword", 2)]),
            between(bag(ALLY), None, &[("iron-sword", 1), ("arrow", 1)]),
            ZoneDeed {
                by: "smith".into(),
                ..puts(1)
            },
            ZoneDeed {
                heap: Some(ZoneHeap::default()),
                ..puts(1)
            },
            ZoneDeed {
                learnt: vec![ZoneSkill {
                    skill: "mining".into(),
                    xp: 1,
                }],
                ..puts(1)
            },
            ZoneDeed {
                to: bag(ALLY),
                ..deed(Laid, "", &[("arrow", -1)], &[])
            },
            ZoneDeed {
                from: bag(ALLY),
                ..deed(Found, "", &[("iron-sword", 1)], &[])
            },
            ZoneDeed {
                from: bag(ALLY),
                ..deed(Laid, "", &[("iron-sword", -1)], &[])
            },
            ZoneDeed {
                from: bag(ALLY),
                ..deed(Sold, "smith", &[("iron-sword", -1)], &[])
            },
        ] {
            assert!(!at.gives(&mut sheet, bad.clone(), NOW), "{bad:?}");
        }
        assert!(at.gives(&mut sheet, puts(30), NOW));
        assert_eq!((sheet.count("arrow"), sheet.everywhere("arrow")), (0, 30));
        // It is not theirs to sell, use, lay down or put there again.
        for kind in [Used, Laid] {
            assert!(!at.gives(&mut sheet, deed(kind, "", &[("arrow", -1)], &[]), NOW));
        }
        assert!(!at.gives(
            &mut sheet,
            deed(Sold, "smith", &[("arrow", -20), (COIN, 10)], &[]),
            NOW
        ));
        assert!(!at.gives(&mut sheet, puts(1), NOW));
        assert!(at.gives(&mut sheet, gets(10), NOW));
        assert!(at.gives(
            &mut sheet,
            between(bag(ALLY), bag(HORSE), &[("arrow", 20)]),
            NOW
        ));
        assert!(!at.gives(&mut sheet, gets(1), NOW));
        assert!(sheet.within(HORSE).contains(&("arrow", 20)));
        assert_eq!((sheet.count("arrow"), sheet.everywhere("arrow")), (10, 30));
        assert_eq!(sheet.count(COIN), coins);
        assert_eq!(
            (sheet.drawn.worth, sheet.drawn.xp),
            (before.worth, before.xp)
        );
    }

    #[test]
    fn a_bag_holds_only_as_much_as_it_can() {
        let mut at = Springy::default();
        let mut sheet = Sheet::starter();
        let bag_of = &RULES.bags[ALLY];
        let stack = RULES.items["log"].stack * bag_of.cells / RULES.items["log"].cells;
        sheet.have.insert("log".into(), u32::MAX);
        let puts = |by: u32| between(None, bag(ALLY), &[("log", by as i32)]);
        assert!(at.gives(&mut sheet, puts(stack), NOW));
        let over = stack * bag_of.worn as u32 + RULES.items["log"].stack;
        assert!(!at.gives(&mut sheet, puts(over), NOW));
        let gems = between(None, bag(ALLY), &[("diamond", 1)]);
        sheet.have.insert("diamond".into(), 1000);
        while at.gives(&mut sheet, gems.clone(), NOW) {}
        assert!(sheet.everywhere("diamond") == 1000 && sheet.count("diamond") > 0);
    }

    #[test]
    fn an_ally_uses_up_what_is_its_own() {
        let mut at = Springy::default();
        let mut sheet = Sheet::starter();
        sheet.have.insert("quiver".into(), 1);
        let uses = |from, what: (&str, i32)| ZoneDeed {
            from,
            ..deed(Used, "", &[what], &[])
        };
        assert!(at.gives(&mut sheet, between(None, bag(ALLY), &[("quiver", 1)]), NOW));
        assert!(!at.gives(&mut sheet, uses(bag(ALLY), ("quiver", 1)), NOW));
        assert!(!at.gives(&mut sheet, uses(bag("moon"), ("quiver", -1)), NOW));
        assert!(!at.gives(&mut sheet, uses(bag(HORSE), ("quiver", -1)), NOW));
        assert!(!at.gives(&mut sheet, uses(None, ("quiver", -1)), NOW));
        assert!(at.gives(&mut sheet, uses(bag(ALLY), ("quiver", -1)), NOW));
        assert!(!at.gives(&mut sheet, uses(bag(ALLY), ("quiver", -1)), NOW));
        let mut two = uses(bag(ALLY), ("iron-sword", -1));
        two.to = bag(HORSE);
        assert!(!at.gives(&mut sheet, two, NOW));
        // What comes out of it is found, for nothing.
        assert!(at.gives(&mut sheet, deed(Found, "", &[("arrow", 1)], &[]), NOW));
        assert_eq!(sheet.drawn.worth.drawn, 0);
    }

    #[test]
    fn what_is_taken_from_a_chest_may_go_straight_into_a_bag() {
        let mut at = Springy::default();
        let mut sheet = Sheet::starter();
        let id = sources::all(Prop).next().unwrap();
        let (item, most) = sources::held(Prop, id).unwrap()[0];
        let had = sheet.count(item);
        let into = |to, n: u32| ZoneDeed {
            to,
            ..moved((Prop, id), "", &[(item, n as i32)], &[])
        };
        let on = shelf(&things::tests::laid().0, zone_shelf::At::Take(1));
        assert!(!at.gives(&mut sheet, into(bag("moon"), 1), NOW));
        assert!(!at.gives(&mut sheet, into(on, 1), NOW));
        assert!(at.gives(&mut sheet, into(bag(HORSE), most), NOW));
        assert!(!at.gives(&mut sheet, into(None, 1), NOW));
        assert_eq!(sheet.count(item), had);
        assert!(sheet.within(HORSE).contains(&(item, most)));
        assert!(sheet.drawn.worth.drawn > 0);
    }

    #[test]
    fn a_house_gives_what_is_there_and_takes_what_fits() {
        let mut at = Springy::default();
        let mut sheet = Sheet {
            bags: Sheet::starter().bags,
            ..Sheet::default()
        };
        let (house, id, item, foot) = things::tests::laid();
        let take = |by, item| {
            let from = shelf(&house, zone_shelf::At::Take(id));
            between(from, None, &[(item, by)])
        };
        assert!(!at.gives(&mut sheet, take(1, &item), NOW), "from afar");
        at.stands = Stands::At(foot);
        assert!(!at.gives(&mut sheet, take(2, &item), NOW));
        assert!(!at.gives(&mut sheet, take(1, "diamond"), NOW));
        let mut nowhere = take(1, &item);
        nowhere.from = shelf("moon", zone_shelf::At::Take(id));
        assert!(!at.gives(&mut sheet, nowhere, NOW));
        let mut straight = take(1, &item);
        straight.to = bag(ALLY);
        assert!(at.gives(&mut sheet, straight, NOW));
        assert_eq!((sheet.count(&item), sheet.everywhere(&item)), (0, 1));
        assert!(!at.gives(&mut sheet, take(1, &item), NOW), "it is gone");
        let worth = u64::from(RULES.items[&item].worth) * HOUR_MS;
        assert_eq!(sheet.drawn.worth.drawn, worth);

        let (house, put, id, foot) = things::tests::free();
        at.stands = Stands::At(foot);
        let item = put.r#ref.clone();
        sheet.have = [(item.clone(), 2), ("diamond".to_owned(), 1)].into();
        let drawn = sheet.drawn.clone();
        let puts = |what: &str, by| {
            let to = shelf(&house, zone_shelf::At::Put(put.clone()));
            between(None, to, &[(what, by)])
        };
        assert!(!at.gives(&mut sheet, puts("diamond", 1), NOW));
        assert!(!at.gives(&mut sheet, puts(&item, 2), NOW));
        assert!(at.gives(&mut sheet, puts(&item, 1), NOW));
        assert!(!at.gives(&mut sheet, puts(&item, 1), NOW), "it is taken");
        let from = shelf(&house, zone_shelf::At::Take(id));
        let back = between(from.clone(), None, &[(&item, 1)]);
        let to = shelf(&house, zone_shelf::At::Put(put.clone()));
        assert!(!at.gives(&mut sheet, between(from, to, &[(&item, 1)]), NOW));
        assert!(at.gives(&mut sheet, back.clone(), NOW));
        assert!(!at.gives(&mut sheet, back, NOW));
        assert_eq!((sheet.count(&item), &sheet.drawn), (2, &drawn));
        assert_eq!(at.shelved.len(), 3);
    }

    fn grid(piles: &[(&str, u32)]) -> Value {
        let piles = piles.iter().map(
            |(item, count)| json!({ "item": { "item_ref": item, "count": count }, "x": 0, "y": 0 }),
        );
        json!({ "placed": piles.collect::<Vec<_>>() })
    }

    #[test]
    fn a_save_from_before_fills_each_bag_once_and_out_of_what_was_laid_down() {
        let save = json!({ "kept": { "grids": {
            "pack": grid(&[(COIN, 10)]),
            "ally 0": grid(&[("arrow", 20), ("moon", 1), ("arrow", 5)]),
            "ally 0:main_hand": grid(&[("iron-sword", 1)]),
            "saddle:1": grid(&[("diamond", 3)]),
            "tack:1:saddle": grid(&[]),
        } } });
        let mut sheet = Sheet::with(&[(COIN, 10)]);
        sheet.laid = [("arrow".to_owned(), 22), ("diamond".to_owned(), 9)].into();
        let filling = Filling::of(&save);
        sheet.fill(&filling);
        assert_eq!(sheet.within(ALLY), [("arrow", 25), ("iron-sword", 1)]);
        assert_eq!(sheet.within("saddle:1"), [("diamond", 3)]);
        // Those it says nothing of have what they first come with.
        for name in ["ally 1", "thrall", "saddle:0", "saddle:2"] {
            assert_eq!(sheet.bags.as_ref().unwrap()[name], RULES.bags[name].first);
        }
        assert_eq!(sheet.laid, [("diamond".to_owned(), 6)].into());
        assert_eq!(sheet.have, [(COIN.to_owned(), 10)].into());

        let once = sheet.clone();
        sheet.fill(&filling);
        assert_eq!(sheet, once);
        let kept: Sheet = serde_json::from_str(&serde_json::to_string(&sheet).unwrap()).unwrap();
        assert_eq!(kept, once);
        assert_eq!(Sheet::of_save(&save).bags, once.bags);
    }

    #[test]
    fn a_bag_is_filled_with_what_it_can_hold_and_the_rest_may_still_be_found() {
        let much = vec![("diamond", 1_000_000); 500];
        let save = json!({ "kept": { "grids": {
            "ally 0": grid(&much),
            "ally 0:chest": grid(&much),
            "pack": grid(&[]),
        } } });
        let mut sheet = Sheet::default();
        sheet.laid.insert("diamond".into(), 1_000_000);
        sheet.fill(&Filling::of(&save));
        let row = &RULES.items["diamond"];
        let most = (RULES.bags[ALLY].cells + 1) * row.stack / row.cells;
        let has = sheet.within(ALLY)[0].1;
        assert!(has <= most, "{has} {most}");
        assert_eq!(sheet.laid["diamond"], 1_000_000 - has);
    }

    #[test]
    fn what_came_out_of_a_bag_since_the_save_is_not_in_it_too() {
        let save = json!({ "kept": {
            "grids": { "pack": grid(&[("arrow", 5)]), "ally 0": grid(&[("arrow", 20)]) },
            "worn": { "by_slot": { "head": { "item_ref": "chain-coif", "count": 1 } } },
        }, "over": [{ "ref": "arrow", "count": 2 }] });
        let mut sheet = Sheet::with(&[("arrow", 15), ("chain-coif", 1)]);
        sheet.fill(&Filling::of(&save));
        assert!(sheet.within(ALLY).contains(&("arrow", 12)));
        assert_eq!(sheet.everywhere("arrow"), 27);
    }

    #[test]
    fn first_gear_is_had_once_by_saves_of_any_age() {
        let fills = |grids: Value| {
            let mut sheet = Sheet::default();
            sheet.fill(&Filling::of(&json!({ "kept": { "grids": grids } })));
            sheet
        };
        // Before each place had its own, all that was worn was in one.
        let old = fills(json!({ "ally 0": grid(&[]), "ally 0 worn": grid(&[("chain-mail", 1)]) }));
        assert_eq!(old.within(ALLY), [("chain-mail", 1), ("iron-sword", 1)]);
        let bare = fills(json!({ "ally 0:main_hand": grid(&[]), "ally 0:chest": grid(&[]) }));
        assert!(bare.within(ALLY).is_empty());
        let bagged = fills(json!({ "ally 0": grid(&[(COIN, 3)]) }));
        assert_eq!(bagged.within(ALLY).len(), RULES.bags[ALLY].first.len() + 1);
        let saddled = fills(json!({ "tack:0:saddle": grid(&[]) }));
        assert_eq!(saddled.within(HORSE), [(DEED, 1)]);
        let held = fills(json!({ "saddle:0": grid(&[]) }));
        assert_eq!(held.within(HORSE), [("riding-saddle", 1)]);
        for odd in [
            json!(null),
            json!([]),
            json!({ "ally 0": 4, "pack": { "placed": 1 } }),
        ] {
            assert_eq!(fills(odd).bags, Sheet::starter().bags);
        }
    }

    #[test]
    fn before_the_bags_are_filled_what_goes_into_them_is_as_laid_down() {
        let mut at = Springy::default();
        let mut sheet = Sheet::with(&[("diamond", 1000)]);
        assert!(!at.gives(
            &mut sheet,
            between(None, bag("moon"), &[("diamond", 1)]),
            NOW
        ));
        assert!(at.gives(
            &mut sheet,
            between(None, bag(ALLY), &[("diamond", 1000)]),
            NOW
        ));
        assert_eq!((sheet.count("diamond"), sheet.laid["diamond"]), (0, 1000));
        let spends = ZoneDeed {
            from: bag(ALLY),
            ..deed(Used, "", &[("diamond", -1), ("arrow", -1)], &[])
        };
        assert!(at.gives(&mut sheet, spends, NOW));
        assert!(at.gives(
            &mut sheet,
            between(bag(ALLY), None, &[("diamond", 999)]),
            NOW
        ));
        assert_eq!(
            (sheet.everywhere("diamond"), sheet.drawn.worth.drawn),
            (999, 0)
        );
        assert!(!at.gives(
            &mut sheet,
            between(bag(ALLY), None, &[("diamond", 999)]),
            NOW
        ));
    }

    #[test]
    fn what_was_not_known_to_be_in_a_bag_opens_to_nothing() {
        let mut at = Springy::default();
        let mut sheet = Sheet::with(&[("gold-bar", 2)]);
        let opens = |count| ZoneDeed {
            from: bag(ALLY),
            ..deed(Used, "", &[("gold-bar", count)], &[])
        };
        assert!(at.gives(&mut sheet, opens(-1_000_000), NOW));
        assert!(!sheet.laid.contains_key("coin"));
        let puts = between(None, bag(ALLY), &[("gold-bar", 2)]);
        assert!(at.gives(&mut sheet, puts, NOW));
        assert!(at.gives(&mut sheet, opens(-3), NOW));
        assert_eq!(sheet.laid.get("coin"), Some(&200));
    }

    #[test]
    fn a_save_says_which_deeds_are_in_it() {
        let told = |told: Value| Filling::of(&json!({ "told": told }));
        let of = told(json!([7, 30]));
        let precedes = [(7, 30), (7, 1), (7, 31), (8, 1)].map(|(p, seq)| of.precedes(p, seq));
        assert_eq!(precedes, [Some(false), Some(false), Some(true), None]);
        for odd in [
            json!(null),
            json!([7]),
            json!([-7, 3]),
            json!("7"),
            json!([7, 1e99]),
        ] {
            assert_eq!(told(odd).precedes(7, 1), None);
        }
    }

    #[test]
    fn a_growth_gives_each_player_its_most_until_it_is_back() {
        let mut tried = 0;
        for (id, growth) in &RULES.growths {
            let (Some(by), Some((item, &most))) = (growth.by.first(), growth.most.iter().next())
            else {
                continue;
            };
            let work = &RULES.works[by];
            let mut at = Springy::default();
            let mut sheet = Sheet::default();
            let take = |n: u32, xp| {
                let learnt = [(work.skill.as_str(), xp)];
                let learnt = &learnt[..usize::from(xp > 0)];
                moved((Growth, id), by, &[(item, n as i32)], learnt)
            };
            assert!(!at.gives(&mut sheet, take(1, work.xp + 1), NOW), "{id}");
            assert!(!at.gives(&mut sheet, take(most + 1, 0), NOW), "{id}");
            let mut by_none = take(1, 0);
            for other in ["", "smelt-copper-bar"] {
                by_none.by = other.into();
                assert!(!at.gives(&mut sheet, by_none.clone(), NOW), "{id}");
            }
            assert!(at.gives(&mut sheet, take(1, work.xp), NOW), "{id}");
            let back = NOW + i64::from(growth.back) * 1000;
            let late = back - 1;
            if most > 1 {
                assert!(at.gives(&mut sheet, take(most - 1, 0), late), "{id}");
            }
            assert!(!at.gives(&mut sheet, take(1, 0), late), "{id}");
            // Another has their own of it.
            at.own = Own::default();
            assert!(at.gives(&mut Sheet::default(), take(most, 0), late));
            let mut at = Springy::default();
            assert!(at.gives(&mut sheet, take(most, 0), NOW), "{id}");
            assert!(at.gives(&mut sheet, take(most, 0), back), "{id}");
            tried += 1;
            if tried == 40 {
                break;
            }
        }
        assert!(tried > 0);
    }

    #[test]
    fn a_vein_past_what_is_baked_gives_what_one_of_its_ore_does_from_the_shared_allowance() {
        assert!(RULES.lodes.len() > 3);
        for (by, lode) in &RULES.lodes {
            let (item, &most) = lode.most.iter().next().unwrap();
            let take = |id: &str, n: u32| moved((Growth, id), by, &[(item, n as i32)], &[]);
            for id in [
                "vein 151,0,vein 3",
                "vein 128,-23,vein 12",
                "vein -23,0,vein 0",
            ] {
                let (mut at, mut sheet) = (Springy::default(), Sheet::default());
                assert!(!at.gives(&mut sheet, take(id, most + 1), NOW), "{id}");
                assert!(at.gives(&mut sheet, take(id, most), NOW), "{id}");
                assert!(!at.gives(&mut sheet, take(id, 1), NOW), "{id}");
                assert!(sheet.drawn.worth.drawn > 0 && sheet.drawn.loose.drawn == 0);
                let back = NOW + i64::from(lode.back) * 1000;
                assert!(at.gives(&mut sheet, take(id, most), back), "{id}");
            }
            for id in [
                "vein 128,0,vein 9999",
                "vein 128,22,vein 9999",
                "vein 151,0",
                "vein 151,0,3",
                "vein 151,0,vein 3,vein 4",
                "vein 0151,0,vein 3",
                "vein +151,0,vein 3",
                "vein 151,-0,vein 3",
                "vein 151,0,vein 03",
                "vein 2001,0,vein 3",
                "vein -2147483648,0,vein 3",
                "tree 151,0,vein 3",
            ] {
                let mut sheet = Sheet::default();
                assert!(
                    !Springy::default().gives(&mut sheet, take(id, 1), NOW),
                    "{id}"
                );
            }
        }
        // Another work than a miner's gives nothing there.
        let honey = moved(
            (Growth, "vein 151,0,vein 3"),
            "draw-honeycomb",
            &[("jar-of-honey", 1)],
            &[],
        );
        assert!(!Springy::default().gives(&mut Sheet::default(), honey, NOW));
    }

    #[test]
    fn who_works_the_richest_caves_past_what_is_baked_all_day_is_refused_nothing() {
        let (by, lode) = (RULES.lodes.iter())
            .max_by_key(|(_, l)| worth(&l.most, |n| u64::from(*n)))
            .unwrap();
        let each = worth(&lode.most, |n| u64::from(*n));
        let all: Vec<_> = (lode.most.iter().map(|(i, n)| (i.as_str(), *n as i32))).collect();
        let (mut at, mut sheet) = (Springy::default(), Sheet::default());
        let every = (each * HOUR_MS / 25_000) as i64;
        for n in 0..(12 * HOUR_MS as i64 / every) {
            let id = format!("vein {},40,vein 1", 100 + n);
            assert!(at.gives(
                &mut sheet,
                moved((Growth, &id), by, &all, &[]),
                NOW + n * every
            ));
        }
    }

    #[test]
    fn what_was_heard_late_of_a_growth_counts_into_the_next_so_the_page_is_not_to_name_it_as_new() {
        let (id, growth) = (RULES.growths.iter())
            .find(|(_, g)| g.most.values().next().is_some_and(|n| *n == 10))
            .unwrap();
        let (by, item) = (growth.by[0].as_str(), growth.most.keys().next().unwrap());
        let take = |n| moved((Growth, id), by, &[(item, n)], &[]);
        let (mut at, mut sheet) = (Springy::default(), Sheet::default());
        assert!(at.gives(&mut sheet, take(5), NOW));
        let late = NOW + i64::from(growth.back) * 1000 + 60_000;
        assert!(at.gives(&mut sheet, take(5), late));
        assert!(!at.gives(&mut sheet, take(10), late));
        // As src/tally.ts tells it.
        assert!(at.gives(&mut sheet, deed(Found, "", &[(item, 10)], &[]), late));
    }

    #[test]
    fn a_growth_teaches_no_more_often_than_there_is_something_to_take() {
        let (id, growth) = (RULES.growths.iter())
            .find(|(_, g)| RULES.works[&g.by[0]].xp > 0)
            .unwrap();
        let (by, times) = (&growth.by[0], growth.most.values().sum::<u32>());
        let work = &RULES.works[by];
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        let lesson = || moved((Growth, id), by, &[], &[(work.skill.as_str(), work.xp)]);
        let tries = 0..times + 5;
        let learnt = tries
            .filter(|_| at.gives(&mut sheet, lesson(), NOW))
            .count();
        assert!((1..=times as usize).contains(&learnt));
        assert!(!at.gives(
            &mut sheet,
            moved((Growth, id), by, &[], &[("napping", 1)]),
            NOW
        ));
    }

    /// What a contract that hung on a day pays, as its page tells it.
    fn paid(day: u64) -> ZoneDeed {
        let job = posted(day)[0];
        let pay = &RULES.contracts[job];
        let xp: Vec<_> = pay.xp.iter().map(|(s, &n)| (s.as_str(), n)).collect();
        let coin = [(COIN, pay.coin as i32)];
        moved((Contract, &format!("{job}:{day}")), "", &coin, &xp)
    }

    #[test]
    fn a_contract_is_paid_once_by_its_row_and_only_if_it_hung_that_day() {
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        let today = paid(TODAY);
        let job = posted(TODAY)[0];
        let coin = RULES.contracts[job].coin as i32;
        let named = |id: &str| moved((Contract, id), "", &[(COIN, 1)], &[]);
        assert_ne!(posted(TODAY), posted(TODAY + 1));
        for bad in [
            named(&format!("{job}:{}", TODAY + 1)),
            named(&format!("{job}:{}", TODAY - 1)),
            named(&format!("{job}:0{TODAY}")),
            named(&format!("{job}:+{TODAY}")),
            named(&format!("{job}: {TODAY}")),
            named(&format!("{job}:-1")),
            named(&format!("{job}:{}", u64::MAX)),
            named(&format!("nobody:{TODAY}")),
            named(job),
            moved(
                (Contract, &format!("{job}:{TODAY}")),
                "",
                &[(COIN, coin + 1)],
                &[],
            ),
            moved(
                (Contract, &format!("{job}:{TODAY}")),
                "",
                &[("diamond", 1)],
                &[],
            ),
            moved(
                (Contract, &format!("{job}:{TODAY}")),
                "",
                &[],
                &[("mining", 1)],
            ),
        ] {
            assert!(!at.gives(&mut sheet, bad.clone(), NOW), "{bad:?}");
        }
        assert!(at.gives(&mut sheet, today.clone(), NOW));
        assert_eq!(sheet.count(COIN), coin as u32);
        assert_eq!(sheet.drawn.worth.drawn, coin as u64 * HOUR_MS);
        for later in [0, 1, 100, 1800, 1801, 1900] {
            assert!(
                !at.gives(&mut sheet, today.clone(), NOW + later * DAY_MS),
                "{later}"
            );
        }
        // That it was paid is known for as long as it could be paid again.
        let until = at.takes[0].full_ms;
        assert!(until > NOW + 1801 * DAY_MS);
    }

    #[test]
    fn nobody_is_paid_for_days_to_come_long_past_or_before_they_were_made() {
        let at = |made_ms| Springy {
            made_ms,
            ..Default::default()
        };
        let gives = |mut at: Springy, day, days| {
            at.gives(&mut Sheet::default(), paid(day), NOW + days * DAY_MS)
        };
        assert!(gives(at(0), 0, 0) && gives(at(0), 0, 300));
        assert!(!gives(at(0), 0, 301), "1801 days ago");
        assert!(!gives(at(0), TODAY + 1, 0) && gives(at(0), TODAY + 1, 1));
        let made = NOW - 3 * DAY_MS;
        assert!(gives(at(made), TODAY - 3, 0) && !gives(at(made), TODAY - 4, 0));
        assert!(gives(at(NOW), TODAY, 0) && !gives(at(NOW), TODAY - 1, 0));
        assert!(gives(at(NOW), TODAY, 9) && !gives(at(NOW), TODAY - 1, 9));
    }

    #[test]
    fn all_the_days_there_were_are_not_paid_for_at_once() {
        let mut at = Springy::default();
        let mut sheet = Sheet::default();
        for day in 0..=TODAY {
            at.gives(&mut sheet, paid(day), NOW);
            for (place, pay) in RULES.bounties.iter().enumerate() {
                let coin = pay.coin as i32;
                let id = format!("{SHARED}:{day}:{place}");
                at.gives(
                    &mut sheet,
                    moved((Bounty, &id), "", &[(COIN, coin)], &[]),
                    NOW,
                );
            }
        }
        assert!(u64::from(sheet.count(COIN)) <= WORTH.most);
    }

    #[test]
    fn a_bounty_is_paid_once_up_to_the_most_its_place_pays() {
        for (place, pay) in RULES.bounties.iter().enumerate() {
            let mut at = Springy::default();
            let mut sheet = Sheet::default();
            let of = |id: &str, coin| moved((Bounty, id), "", &[(COIN, coin)], &[]);
            let id = format!("{SHARED}:{TODAY}:{place}");
            let most = pay.coin as i32;
            for bad in [
                of(&id, most + 1),
                of(&format!("{}:{TODAY}:{place}", SHARED + 1), 1),
                of(&format!("{SHARED}:{}:{place}", TODAY + 1), 1),
                of(&format!("{SHARED}:{TODAY}:{}", RULES.bounties.len()), 1),
                of(&format!("{SHARED}:{TODAY}:0{place}"), 1),
                of(&format!("0{SHARED}:{TODAY}:{place}"), 1),
                of(&format!("{id}:"), 1),
                of(&format!("{SHARED}:{TODAY}"), 1),
            ] {
                assert!(!at.gives(&mut sheet, bad.clone(), NOW), "{bad:?}");
            }
            let xp: Vec<_> = pay.xp.iter().map(|(s, &n)| (s.as_str(), n)).collect();
            let all = moved((Bounty, &id), "", &[(COIN, most)], &xp);
            assert!(at.gives(&mut sheet, all.clone(), NOW));
            assert!(!at.gives(&mut sheet, all, NOW));
            assert!(!at.gives(&mut sheet, of(&id, 1), NOW + 100 * DAY_MS));
        }
    }

    #[test]
    fn the_rules_name_only_what_there_is() {
        for (id, growth) in &RULES.growths {
            assert!(
                !growth.by.is_empty() && growth.by.iter().all(|b| RULES.works.contains_key(b)),
                "{id}"
            );
            assert!(
                growth.most.keys().all(|i| RULES.items.contains_key(i)),
                "{id}"
            );
            assert!(growth.back > 0, "{id}");
        }
        for pay in RULES.contracts.values().chain(&RULES.bounties) {
            assert!(pay.xp.keys().all(|s| RULES.levels.contains_key(s)));
        }
        for kind in [Prop, Foe] {
            for id in sources::all(kind) {
                let held = sources::held(kind, id).unwrap();
                assert!(
                    !held.is_empty()
                        && held
                            .iter()
                            .all(|(i, n)| RULES.items.contains_key(*i) && *n > 0),
                    "{id}"
                );
            }
        }
    }

    #[test]
    fn what_hangs_on_a_day_is_what_the_page_hangs_up() {
        let all: Vec<(u64, Vec<String>)> =
            serde_json::from_str(include_str!("posted.json")).unwrap();
        assert!(all.len() >= 400);
        for (day, jobs) in all {
            assert_eq!(posted(day)[..], jobs, "day {day}");
            assert!(jobs.iter().all(|j| RULES.contracts.contains_key(j)));
        }
        let hung: std::collections::BTreeSet<_> = (0..400).flat_map(posted).collect();
        assert_eq!(hung.len(), RULES.contracts.len());
    }

    #[test]
    fn no_deeds_make_more_than_the_allowance_and_what_is_paid_for() {
        let mut seed = 7u64;
        let mut roll = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % n as u64) as usize
        };
        let items: Vec<&str> = RULES.items.keys().map(String::as_str).collect();
        let shops: Vec<&str> = RULES.shops.keys().map(String::as_str).collect();
        let works: Vec<&str> = RULES.works.keys().map(String::as_str).collect();
        let skills: Vec<&str> = RULES.levels.keys().map(String::as_str).collect();
        let mut done = [0; 7];
        for _ in 0..60 {
            let mut sheet = Sheet::starter();
            let begun = sheet.worth();
            let (mut now, mut passed) = (NOW, 0u64);
            for _ in 0..500 {
                let kind = [Found, Used, Bought, Sold, Made, Laid][roll(6)];
                let by = match kind {
                    Bought | Sold => shops[roll(shops.len())],
                    _ => works[roll(works.len())],
                };
                let mut changes: Vec<(&str, i32)> = Vec::new();
                for _ in 0..roll(4) {
                    let held: Vec<&str> = sheet
                        .have
                        .keys()
                        .map(|i| RULES.items.get_key_value(i).unwrap().0.as_str())
                        .collect();
                    let item = if roll(2) == 0 && !held.is_empty() {
                        held[roll(held.len())]
                    } else {
                        items[roll(items.len())]
                    };
                    let much = [1, 2, 5, 40, 3000, i32::MAX][roll(6)];
                    let sign = if roll(4) == 0 {
                        roll(2) == 0
                    } else {
                        matches!(kind, Found | Bought)
                    };
                    changes.push((item, if sign { much } else { -much }));
                }
                let bill = |prices: &BTreeMap<String, u32>| {
                    changes
                        .iter()
                        .map(|(i, n)| {
                            i64::from(prices.get(*i).copied().unwrap_or(0)) * i64::from(*n)
                        })
                        .sum::<i64>()
                };
                let coins = match kind {
                    Bought => bill(&RULES.shops[by].wares),
                    Sold => bill(&RULES.shops[by].pays),
                    _ => 0,
                };
                if coins != 0 && roll(5) > 0 {
                    changes.push((COIN, i32::try_from(-coins).unwrap_or(i32::MIN)));
                }
                if kind == Made && roll(2) == 0 {
                    let work = &RULES.works[by];
                    changes = work
                        .takes
                        .iter()
                        .map(|(i, n)| (i.as_str(), -(*n as i32)))
                        .collect();
                    changes.extend(
                        work.makes
                            .iter()
                            .map(|(i, n)| (i.as_str(), *n as i32 * (1 + roll(2) as i32))),
                    );
                }
                let learnt: Vec<_> = (0..roll(2))
                    .map(|_| {
                        (
                            skills[roll(skills.len())],
                            [1, 90, 50_000, u32::MAX][roll(4)],
                        )
                    })
                    .collect();
                let deed = deed(kind, by, &changes, &learnt);
                let step = [0, 1000, 600_000, -5_000_000][roll(4)];
                passed += step.max(0) as u64;
                now += step;
                let before = sheet.worth();
                if sheet.next(deed, now) == Weighed::Done {
                    done[kind as usize] += 1;
                    if !matches!(kind, Found | Made) {
                        assert!(sheet.worth() <= before, "{kind:?} by {by}: {changes:?}");
                    }
                }
                let most = WORTH.most + (passed * WORTH.hourly).div_ceil(HOUR_MS);
                assert!(sheet.worth() <= begun + most);
                let learnt: u64 = sheet.skills.values().map(|x| u64::from(*x)).sum();
                assert!(
                    learnt <= LEARNT.most + (passed * LEARNT.hourly).div_ceil(HOUR_MS) + 1000 * 500
                );
                assert!(sheet.have.values().all(|n| *n > 0));
            }
        }
        assert!(done[1..].iter().all(|n| *n > 20), "{done:?}");
    }

    #[test]
    fn a_page_that_lies_ends_with_no_more_than_the_zone_gave() {
        let mut seed = 618u64;
        let mut roll = |n: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) % n as u64) as usize
        };
        /// What it is, by its kind and id, the work that takes of it, and all it gives.
        type Gives = (
            ZoneSourceKind,
            &'static str,
            &'static str,
            Vec<(&'static str, u32)>,
        );
        let mut sources: Vec<Gives> = Vec::new();
        for kind in [Prop, Foe] {
            let some = sources::all(kind).step_by(997).take(6);
            sources
                .extend(some.map(|id| (kind, id, "", sources::held(kind, id).unwrap().to_vec())));
        }
        // None of these is back before the round is over.
        let slow = RULES.growths.iter().filter(|(_, g)| g.back > 300);
        sources.extend(slow.step_by(997).take(6).map(|(id, g)| {
            let most = g.most.iter().map(|(item, n)| (item.as_str(), *n));
            (Growth, id.as_str(), g.by[0].as_str(), most.collect())
        }));
        assert_eq!(sources.len(), 18);
        let bags = ["", "", ALLY, HORSE, "ally 1"];
        let place = |bag: &str| (!bag.is_empty()).then(|| self::bag(bag)).flatten();
        let mut done = [0; 7];
        for _ in 0..80 {
            let mut springs = standing();
            let mut both = [Sheet::starter(), Sheet::starter()];
            let mut most: BTreeMap<String, u64> = BTreeMap::new();
            for sheet in &both {
                for (item, n) in sheet
                    .bags
                    .iter()
                    .flat_map(|b| b.values())
                    .chain([&sheet.have])
                    .flatten()
                {
                    *most.entry(item.clone()).or_default() += u64::from(*n);
                }
            }
            let mut opened = std::collections::BTreeSet::new();
            let mut found = [0u64; 2];
            let mut sent: Vec<(usize, ZoneDeed)> = Vec::new();
            for n in 0..400i64 {
                let (now, who) = (NOW + n * 500, roll(2));
                if roll(8) == 0 && !sent.is_empty() {
                    let (who, deed) = sent[roll(sent.len())].clone();
                    let was = both[who].clone();
                    springs.weigh(&mut both[who], 1, &deed, now);
                    assert_eq!(both[who], was, "one sent again counts once");
                    continue;
                }
                let sheet = &mut both[who];
                let from = bags[roll(bags.len())];
                let has: Vec<_> = match from {
                    "" => sheet.have.keys().cloned().collect(),
                    bag => sheet.bags.as_ref().unwrap()[bag].keys().cloned().collect(),
                };
                let item = match has.get(roll(has.len() + 1)) {
                    Some(item) => RULES.items.get_key_value(item).unwrap().0.as_str(),
                    None => ["diamond", "arrow", COIN][roll(3)],
                };
                let much = [1, 1, 2, 30, 3000, i32::MAX][roll(6)];
                let to = bags[roll(bags.len())];
                let kind = roll(7);
                let one = match kind {
                    0 => deed(Found, "", &[(item, much)], &[]),
                    1 => ZoneDeed {
                        from: place(from),
                        ..deed(Used, "", &[(item, -much)], &[])
                    },
                    2 => deed(Laid, "", &[(item, -much)], &[]),
                    3 => between(place(from), place(to), &[(item, much)]),
                    4 => lays(0.0, &[(item, much as u32)], from),
                    5 => {
                        let there = springs.heaps.lying();
                        let (heap, number, item, left) = match there.get(roll(there.len() + 1)) {
                            Some((heap, number, item, left)) => {
                                (*heap, *number, item.as_str(), *left)
                            }
                            None => (roll(9) as u64, 1, item, 1),
                        };
                        let item = RULES.items.get_key_value(item).unwrap().0.as_str();
                        let much = [1, left as i32, left as i32 + 1][roll(3)];
                        lifts((heap, 0, 0, number), (item, much), to)
                    }
                    _ => {
                        let (kind, id, by, held) = &sources[roll(sources.len())];
                        let (item, n) = held[roll(held.len())];
                        let much = [1, n as i32, n as i32 + 1][roll(3)];
                        ZoneDeed {
                            to: place(to),
                            ..moved((*kind, id), by, &[(item, much)], &[])
                        }
                    }
                };
                let before = sheet.clone();
                sent.push((
                    who,
                    ZoneDeed {
                        seq: sheet.ack(1) + 1,
                        ..one.clone()
                    },
                ));
                if !springs.gives(sheet, one.clone(), now) {
                    continue;
                }
                done[kind] += 1;
                match kind {
                    0 => {
                        let again = before.laid.get(item).copied().unwrap_or(0);
                        let new = u64::from(much as u32 - again.min(much as u32));
                        *most.entry(item.into()).or_default() += new;
                        found[who] += new * u64::from(RULES.items[item].worth);
                    }
                    1 => {
                        *most.get_mut(item).unwrap() -= much as u64;
                        if let Some((within, each)) = &RULES.items[item].opens {
                            *most.entry(within.clone()).or_default() +=
                                much as u64 * u64::from(*each);
                        }
                    }
                    6 => {
                        let Some(At::Source(source)) = one.from.clone().unwrap().place else {
                            unreachable!()
                        };
                        if opened.insert((source.kind, source.id.clone())) {
                            let of = sources.iter().find(|(k, id, ..)| {
                                (*k, *id) == (source.kind(), source.id.as_str())
                            });
                            for (item, n) in &of.unwrap().3 {
                                *most.entry((*item).into()).or_default() += u64::from(*n);
                            }
                        }
                    }
                    _ => {}
                }
                let mut all: BTreeMap<String, u64> = BTreeMap::new();
                for sheet in &both {
                    let bags = sheet.bags.iter().flat_map(|b| b.values());
                    for (item, n) in bags.chain([&sheet.have, &sheet.laid]).flatten() {
                        *all.entry(item.clone()).or_default() += u64::from(*n);
                    }
                }
                for (_, _, item, n) in springs.heaps.lying() {
                    *all.entry(item).or_default() += u64::from(n);
                }
                for (item, n) in all {
                    let most = most.get(&item).copied().unwrap_or(0);
                    assert!(n <= most, "{n} {item} of {most} after {one:?}");
                }
                let most = 25_000 + (n as u64 * 500 * 10_000).div_ceil(HOUR_MS);
                assert!(found[who] <= most, "{found:?}");
            }
        }
        assert!(done.iter().all(|n| *n > 100), "{done:?}");
    }

    /// One that lays such a heap at `x`, from a bag if that has a name, and one that takes from it.
    fn lays(x: f32, items: &[(&str, u32)], from: &str) -> ZoneDeed {
        let gone: Vec<_> = items.iter().map(|&(i, n)| (i, -(n as i32))).collect();
        let place = |p| Some(ZonePlace { place: Some(p) });
        ZoneDeed {
            from: (!from.is_empty())
                .then(|| place(At::Bag(from.into())))
                .flatten(),
            to: place(At::Lying(ZoneLying::default())),
            heap: Some(crate::heaps::tests::told([x, 0.0, 0.0], items)),
            ..deed(Laid, "", &gone, &[])
        }
    }

    fn lifts(
        (heap, page, seq, number): (u64, u32, u32, u32),
        what: (&str, i32),
        to: &str,
    ) -> ZoneDeed {
        let place = |p| Some(ZonePlace { place: Some(p) });
        ZoneDeed {
            from: place(At::Lying(ZoneLying {
                heap,
                page,
                seq,
                number,
            })),
            to: (!to.is_empty())
                .then(|| place(At::Bag(to.into())))
                .flatten(),
            ..deed(ZoneDeedKind::Moved, "", &[what], &[])
        }
    }

    fn standing() -> Springy {
        let mut springs = Springy::default();
        springs.trail.goes(NOW, &Place::default(), &[]);
        springs
    }

    #[test]
    fn a_heap_is_laid_only_of_what_is_given_up_and_within_reach() {
        let mut springs = standing();
        let mut ann = Sheet {
            bags: Sheet::starter().bags,
            ..Sheet::with(&[("iron-sword", 1), ("arrow", 90), (COIN, 9)])
        };
        let good = lays(1.0, &[("iron-sword", 1), (COIN, 4), (COIN, 5)], "");
        let mut bad: Vec<(&str, ZoneDeed)> = Vec::new();
        let mut odd = |why, does: &dyn Fn(&mut ZoneDeed)| {
            let mut one = good.clone();
            does(&mut one);
            bad.push((why, one));
        };
        fn item(d: &mut ZoneDeed, n: usize) -> &mut kbve_proto::kbve::chuckrpg::v1::ZoneLoose {
            &mut d.heap.as_mut().unwrap().items[n]
        }
        fn held(d: &mut ZoneDeed) -> &mut kbve_proto::kbve::item::v1::HeldItem {
            item(d, 0).item.as_mut().unwrap()
        }
        odd("more than is given", &|d| {
            item(d, 1).item.as_mut().unwrap().count = 5
        });
        odd("less", &|d| _ = d.heap.as_mut().unwrap().items.pop());
        odd("other", &|d| held(d).item_ref = "crystal-sword".into());
        odd("unknown", &|d| held(d).item_ref = "moon".into());
        odd("none of it", &|d| held(d).count = 0);
        odd("wrapped", &|d| {
            item(d, 1).item.as_mut().unwrap().count = u32::MAX;
            item(d, 2).item.as_mut().unwrap().count = 10;
        });
        odd("nothing", &|d| item(d, 0).item = None);
        odd("a number twice", &|d| item(d, 1).number = 1);
        odd("from 0", &|d| item(d, 0).number = 0);
        odd("worn", &|d| held(d).wear = u32::MAX);
        odd("tier", &|d| held(d).tier = u32::MAX);
        odd("long", &|d| held(d).of_ref = Some("x".repeat(9000)));
        odd("of", &|d| held(d).of_ref = Some("<b>".into()));
        odd("a print of a sword", &|d| item(d, 0).print = Some(0));
        odd("sigil", &|d| item(d, 0).sigil = "sigil-of-gold".into());
        odd("bound to it as a sigil", &|d| {
            item(d, 0).sigil = "arrow".into()
        });
        odd("no heap", &|d| d.heap = None);
        odd("nowhere", &|d| d.heap.as_mut().unwrap().at = None);
        odd("no place", &|d| d.to = None);
        odd("a named place", &|d| {
            let place = Some(At::Lying(ZoneLying {
                heap: 4,
                ..ZoneLying::default()
            }));
            d.to = Some(ZonePlace { place });
        });
        odd("moved", &|d| d.kind = ZoneDeedKind::Moved.into());
        odd("used", &|d| d.kind = Used.into());
        odd("found", &|d| d.kind = Found.into());
        odd("by", &|d| d.by = "smith".into());
        odd("teaches", &|d| {
            d.learnt = vec![ZoneSkill {
                skill: "mining".into(),
                xp: 1,
            }];
        });
        odd("from a source", &|d| {
            d.from = moved((Prop, "0,0,3"), "", &[], &[]).from;
        });
        odd("off a bag it is not in", &|d| {
            let place = Some(At::Bag("ally 0".into()));
            d.from = Some(ZonePlace { place });
        });
        odd("below", &|d| d.heap.as_mut().unwrap().below = true);
        for (why, x, y) in [
            ("far", 17.0, 0.0),
            ("high", 0.0, 41.0),
            ("no number", f32::NAN, 0.0),
            ("no end", 0.0, f32::INFINITY),
        ] {
            let at = kbve_proto::kbve::common::v1::Vec3F { x, y, z: 0.0 };
            odd(why, &|d| d.heap.as_mut().unwrap().at = Some(at));
        }
        bad.push(("empty", lays(0.0, &[], "")));
        bad.push(("too many", lays(0.0, &[("arrow", 1); 33], "")));
        bad.push(("arrows too far", lays(81.0, &[("arrow", 1)], "")));
        bad.push(("more than there are", lays(0.0, &[("arrow", 91)], "")));
        for (why, one) in bad {
            assert!(!springs.gives(&mut ann, one, NOW), "{why}");
            assert!(springs.shifts.is_empty(), "{why}");
        }
        assert!(springs.gives(&mut ann, good, NOW));
        assert!(springs.gives(&mut ann, lays(80.0, &[("arrow", 1); 32], ""), NOW));
        assert_eq!((ann.count("arrow"), ann.count(COIN)), (58, 0));
        assert!(
            ann.laid.is_empty(),
            "it is there and not to be found as well"
        );
    }

    #[test]
    fn an_entry_is_taken_once_in_parts_by_deed_or_by_name() {
        let mut springs = standing();
        let mut ann = Sheet {
            bags: Sheet::starter().bags,
            ..Sheet::with(&[("iron-sword", 1), (COIN, 9)])
        };
        let all = lays(1.0, &[("iron-sword", 1), (COIN, 9)], "");
        assert!(springs.gives(&mut ann, all, NOW));
        let seq = ann.ack(1);
        for (why, at, what, to) in [
            ("another entry's", (0, 1, seq, 1), (COIN, 1), ""),
            ("no entry", (0, 1, seq, 3), (COIN, 1), ""),
            ("more", (0, 1, seq, 2), (COIN, 10), ""),
            ("none", (0, 1, seq, 2), (COIN, 0), ""),
            ("less than none", (0, 1, seq, 2), (COIN, -1), ""),
            ("another page's", (0, 2, seq, 2), (COIN, 1), ""),
            ("another deed's", (0, 1, seq + 1, 2), (COIN, 1), ""),
            ("no heap", (77, 1, seq, 2), (COIN, 1), ""),
            ("no bag", (0, 1, seq, 2), (COIN, 1), "ally 9"),
        ] {
            assert!(!springs.gives(&mut ann, lifts(at, what, to), NOW), "{why}");
        }
        let mut both = lifts((0, 1, seq, 2), (COIN, 1), "");
        both.changes
            .extend(lifts((0, 1, seq, 1), ("iron-sword", 1), "").changes);
        assert!(!springs.gives(&mut ann, both, NOW), "of one entry alone");
        let mut taught = lifts((0, 1, seq, 2), (COIN, 1), "");
        taught.by = "ore".into();
        assert!(!springs.gives(&mut ann, taught, NOW));

        let drawn = ann.drawn.worth.clone();
        assert!(springs.gives(&mut ann, lifts((0, 1, seq, 2), (COIN, 4), ""), NOW));
        assert!(springs.gives(&mut ann, lifts((0, 0, seq, 2), (COIN, 2), "ally 0"), NOW));
        assert!(springs.gives(&mut ann, lifts((1, 0, 0, 2), (COIN, 3), ""), NOW));
        assert!(!springs.gives(&mut ann, lifts((1, 0, 0, 2), (COIN, 1), ""), NOW));
        assert!(springs.gives(&mut ann, lifts((1, 0, 0, 1), ("iron-sword", 1), ""), NOW));
        assert!(!springs.gives(&mut ann, lifts((1, 0, 0, 1), ("iron-sword", 1), ""), NOW));
        assert_eq!((ann.count("iron-sword"), ann.count(COIN)), (1, 7));
        assert_eq!(ann.bags.as_ref().unwrap()["ally 0"][COIN], 2);
        assert_eq!(ann.drawn.worth, drawn, "the zone held it");

        // Out of a bag straight there, and gathered from further off than one reaches.
        assert!(springs.gives(&mut ann, lays(14.0, &[(COIN, 2)], "ally 0"), NOW));
        assert!(!springs.gives(&mut ann, lays(14.0, &[(COIN, 1)], "ally 0"), NOW));
        assert!(!springs.gives(&mut ann, lifts((2, 0, 0, 1), (COIN, 2), ""), NOW));
        assert!(springs.gives(&mut ann, lifts((2, 0, 0, 1), (COIN, 2), "ally 0"), NOW));
    }

    #[test]
    fn what_came_off_the_ground_is_told_as_it_is_until_a_save_has_it() {
        let mut springs = standing();
        let mut ann = Sheet::with(&[("iron-sword", 3), ("arrow", 2)]);
        ann.meets(1);
        let mut all = lays(
            0.0,
            &[("iron-sword", 1), ("iron-sword", 2), ("arrow", 2)],
            "",
        );
        let first = &mut all.heap.as_mut().unwrap().items[0];
        first.item.as_mut().unwrap().wear = 7;
        first.sigil = "sigil-of-the-edge".into();
        all.heap.as_mut().unwrap().items[1]
            .item
            .as_mut()
            .unwrap()
            .wear = 3;
        assert!(springs.gives(&mut ann, all, NOW));
        for (number, what) in [
            (3, ("arrow", 2)),
            (1, ("iron-sword", 1)),
            (2, ("iron-sword", 2)),
        ] {
            assert!(springs.gives(&mut ann, lifts((1, 0, 0, number), what, ""), NOW));
        }
        let told: Vec<_> = (ann.wire().taken.into_iter())
            .map(|l| (l.item.unwrap(), l.print, l.sigil))
            .map(|(i, print, sigil)| (i.count, i.wear, print, sigil))
            .collect();
        let first = (1, 7, None, "sigil-of-the-edge".to_owned());
        assert_eq!(told, [first, (2, 3, None, String::new())]);
        let json = serde_json::to_value(&ann).unwrap();
        assert_eq!(
            json["taken"][1],
            json!({ "page": 1, "seq": 4, "item": "iron-sword", "count": 2, "wear": 3 })
        );
        assert_eq!(serde_json::from_value::<Sheet>(json).unwrap(), ann);

        ann.saved((5, 9));
        assert_eq!(ann.taken.len(), 2, "nobody knows that page");
        ann.saved((1, 3));
        assert_eq!(ann.taken.len(), 1);
        ann.meets(2);
        let mut later = ann.clone();
        later.taken[0].page = 2;
        later.saved((1, 9));
        assert_eq!(later.taken.len(), 1, "that is of a page after it");
        ann.saved((2, 0));
        assert!(ann.taken.is_empty(), "that page began with it");
        for _ in 0..TOLD + 9 {
            let mut one = lays(0.0, &[("iron-sword", 1)], "");
            let item = &mut one.heap.as_mut().unwrap().items[0].item;
            item.as_mut().unwrap().wear = 1;
            assert!(springs.gives(&mut ann, one, NOW));
            let of = lifts((0, 1, ann.ack(1), 1), ("iron-sword", 1), "");
            assert!(springs.gives(&mut ann, of, NOW));
        }
        assert_eq!(ann.taken.len(), TOLD);
    }

    #[test]
    fn a_picture_is_one_there_is_and_is_told_of_as_it_was() {
        const PORTRAIT: &str = "old-portrait";
        let mut springs = standing();
        let mut ann = Sheet::with(&[(PORTRAIT, 1)]);
        let there = prints(PORTRAIT);
        assert!(there > 0);
        let shows = |print| {
            let mut one = lays(0.0, &[(PORTRAIT, 1)], "");
            one.heap.as_mut().unwrap().items[0].print = Some(print);
            one
        };
        for print in [there, u32::MAX] {
            assert!(!springs.gives(&mut ann, shows(print), NOW));
        }
        assert!(springs.gives(&mut ann, shows(there - 1), NOW));
        assert!(springs.gives(&mut ann, lifts((1, 0, 0, 1), (PORTRAIT, 1), ""), NOW));
        assert_eq!(ann.wire().taken[0].print, Some(there - 1));
    }

    #[test]
    fn what_one_who_is_new_lays_down_has_to_be_found() {
        let mut springs = standing();
        springs.young = true;
        let mut new = Sheet::with(&[("iron-sword", 2)]);
        for _ in 0..2 {
            assert!(springs.gives(&mut new, lays(0.0, &[("iron-sword", 1)], ""), NOW));
        }
        springs.young = false;
        let mut ann = Sheet::default();
        let take = |heap| lifts((heap, 0, 0, 1), ("iron-sword", 1), "");
        assert!(springs.gives(&mut ann, take(1), NOW));
        let drawn = ann.drawn.worth.clone();
        let mut found = Sheet::default();
        assert!(springs.gives(&mut found, deed(Found, "", &[("iron-sword", 1)], &[]), NOW));
        assert_eq!(
            drawn.drawn + drawn.spare,
            found.drawn.worth.drawn + found.drawn.worth.spare
        );
        ann.tires(NOW);
        let shifts = springs.shifts.len();
        assert!(!springs.gives(&mut ann, take(2), NOW));
        assert_eq!(springs.shifts.len(), shifts, "it lies there still");
        // What one who is not new laid costs nothing, though there is nothing left to draw on.
        assert!(springs.gives(&mut ann, lays(0.0, &[("iron-sword", 1)], ""), NOW));
        assert!(springs.gives(&mut ann, take(3), NOW));
        let day = NOW + 86_400_000;
        springs.trail.goes(day, &Place::default(), &[]);
        assert!(!springs.gives(&mut ann, take(2), day), "it is long gone");
    }

    #[test]
    fn a_sheet_from_before_there_were_trades_has_none() {
        let old = json!({ "have": { "coin": 3 }, "taken": [] });
        let sheet: Sheet = serde_json::from_value(old).unwrap();
        assert!(sheet.deals.is_empty() && sheet.wire().deals.is_empty());
        let json = serde_json::to_value(&sheet).unwrap();
        assert!(json.get("deals").is_none());

        let coin = Loose {
            item: "coin".into(),
            count: 2,
            ..Loose::default()
        };
        let after = sheet.traded(7, [&[coin], &[]], false, NOW).unwrap();
        let json = serde_json::to_value(&after).unwrap();
        assert_eq!(json["deals"][0]["table"], 7);
        assert_eq!(
            json["deals"][0]["gave"],
            json!([{ "item": "coin", "count": 2 }])
        );
        assert_eq!(serde_json::from_value::<Sheet>(json).unwrap(), after);
    }

    #[test]
    fn all_trades_that_are_kept_take_little_room() {
        let longest = RULES.items.keys().max_by_key(|i| i.len()).unwrap();
        let pile = Loose {
            item: longest.clone(),
            count: 99,
            wear: 1_000_000,
            print: Some(99),
            sigil: Some("s".repeat(48)),
            ..Loose::default()
        };
        assert!(2 * piles() <= DEALT, "one trade is always possible");
        let mut sheet = Sheet::default();
        let deal = |table, n: usize, settled| Deal {
            table,
            gave: vec![pile.clone(); n],
            got: Vec::new(),
            settled,
        };
        sheet.deals = (0..40).map(|t| deal(t, 20, t % 2 == 0)).collect();
        sheet.sheds();
        let waits = |s: &Sheet| s.deals.iter().filter(|d| !d.settled).count();
        assert_eq!(
            (waits(&sheet), sheet.deals.len()),
            (20, 20),
            "none that waits goes"
        );
        sheet.deals = (0..12).map(|t| deal(t, 20, true)).collect();
        for table in 12..200 {
            sheet = sheet.traded(table, [&[], &[]], false, NOW).unwrap();
            sheet.settles(&(0..=table).collect::<Vec<_>>());
            assert!(sheet.dealt_piles() <= DEALT && sheet.deals.len() <= DEALS);
        }
        sheet.deals = vec![deal(0, DEALT, false)];
        let json = serde_json::to_string(&sheet).unwrap();
        assert!(json.len() < 48 << 10, "{}", json.len());
    }
}
