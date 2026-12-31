//! What has been taken from the village's houses and put down in them.

use std::collections::BTreeMap;

use kbve_proto::kbve::chuckrpg::v1::{ZoneAsk, ZonePut, ZoneThing, zone_ask, zone_thing};

use crate::sources::{NO_THING, SPENT};

/// How long until what was taken is there again, and what was put down is gone.
pub const BACK_MS: i64 = 30 * 60 * 1000;
/// How far from their feet a player may reach, metres, with room for a slow
/// link: the game's own is 2.2 from the eye.
const REACH: f32 = 4.0;

type Place = [f32; 3];

/// A house as `bake/valley.mjs` lists it, everything in the valley's metres.
#[derive(serde::Deserialize)]
struct House {
    things: BTreeMap<u32, Laid>,
    slots: Vec<Slot>,
}

#[derive(serde::Deserialize)]
struct Laid {
    at: Place,
    r#ref: String,
}

#[derive(serde::Deserialize)]
struct Slot {
    /// What a thing put here is called.
    id: u32,
    into: u32,
    slot: u32,
    at: Place,
    refs: Vec<String>,
}

/// How a place in a house is that is not as it was laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct Lies {
    /// What was put there; None where what was laid out is gone.
    pub item: Option<String>,
    /// Whether that came out of what the zone holds, and not from a guest or one who is only just made.
    pub kept: bool,
    pub until_ms: i64,
}

/// How the file has a place in a house, None for as laid out.
pub type Spot = (String, u32, Option<Lies>);

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// What was laid out there goes.
    Takes,
    /// What was put there goes.
    Lifts { item: String, kept: bool },
    /// Something is put there, as long as what it lies in is.
    Puts { into: u32, item: String, kept: bool },
}

/// One thing taken from a house or put down in it, still to be written.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelved {
    pub house: String,
    pub id: u32,
    pub how: How,
    pub until_ms: i64,
}

impl Shelved {
    /// How that leaves the place.
    fn after(&self) -> Option<Lies> {
        let (item, kept) = match &self.how {
            How::Takes => (None, false),
            How::Lifts { .. } => return None,
            How::Puts { item, kept, .. } => (Some(item.clone()), *kept),
        };
        Some(Lies {
            item,
            kept,
            until_ms: self.until_ms,
        })
    }

    fn at(&self, house: &str, id: u32) -> bool {
        self.id == id && self.house == house
    }
}

/// Where one who reaches for something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stands {
    At([f32; 3]),
    /// Not in the valley, or nobody knows.
    Nowhere,
    /// They were near when it was first weighed.
    Been,
}

impl Stands {
    fn near(&self, at: &Place) -> bool {
        match self {
            Self::At(foot) => {
                let [x, y, z] = [0, 1, 2].map(|i| at[i] - foot[i]);
                x.hypot(z) < REACH && y.abs() < REACH
            }
            Self::Nowhere => false,
            Self::Been => true,
        }
    }
}

/// What comes of reaching for something: what it is, and whether the zone held it before.
#[derive(Debug, PartialEq)]
pub struct Reached {
    pub shelved: Shelved,
    pub item: String,
    pub held: bool,
}

pub struct Things {
    houses: BTreeMap<String, (House, BTreeMap<u32, Lies>)>,
    /// What those did whose characters are kept, by who has them, until it is in the file. Nobody is told of it before.
    owed: Vec<(String, Shelved)>,
    /// What guests did, which is so at once, until it is in the file.
    asides: Vec<Shelved>,
    /// Whether there is a file.
    files: bool,
    news: Vec<ZoneThing>,
}

impl Default for Things {
    fn default() -> Self {
        let houses: BTreeMap<String, House> = serde_json::from_str(include_str!("houses.json"))
            .expect("houses.json is baked by bake/valley.mjs");
        Self {
            houses: houses
                .into_iter()
                .map(|(key, house)| (key, (house, BTreeMap::new())))
                .collect(),
            owed: Vec::new(),
            asides: Vec::new(),
            files: false,
            news: Vec::new(),
        }
    }
}

fn told(house: &str, change: zone_thing::Change) -> ZoneThing {
    ZoneThing {
        house: house.into(),
        change: Some(change),
    }
}

impl House {
    fn change(&self, id: u32, lies: Option<&Lies>) -> Option<zone_thing::Change> {
        let Some(lies) = lies else {
            return Some(zone_thing::Change::Back(id));
        };
        let Some(item) = &lies.item else {
            return Some(zone_thing::Change::Taken(id));
        };
        let slot = self.slots.iter().find(|s| s.id == id)?;
        Some(zone_thing::Change::Put(ZonePut {
            into: slot.into,
            slot: slot.slot,
            r#ref: item.clone(),
        }))
    }
}

impl Things {
    /// As the file has them, which is to be told what changes.
    pub fn of(all: Vec<Spot>) -> Self {
        let mut things = Self {
            files: true,
            ..Self::default()
        };
        things.corrects(all);
        things.news.clear();
        things
    }

    pub fn has(&self, house: &str) -> bool {
        self.houses.contains_key(house)
    }

    /// What it comes to that `who`, or a guest, reaches for something. Changes nothing.
    pub fn reach(
        &self,
        who: Option<&str>,
        stands: Stands,
        house: &str,
        ask: &zone_ask::Ask,
        now_ms: i64,
    ) -> Result<Reached, &'static str> {
        const FAR: &str = "that is out of reach";
        let (of, lies) = self.houses.get(house).ok_or(NO_THING)?;
        let is = |id: u32| {
            let own = self.owed.iter().filter(|(by, _)| Some(by.as_str()) == who);
            let last = own.map(|(_, s)| s).rfind(|s| s.at(house, id));
            let now = last.map_or_else(|| lies.get(&id).cloned(), Shelved::after);
            now.filter(|l| l.until_ms > now_ms)
        };
        // Until it is in the file, what another did may still not stand.
        let waits = |id: u32| {
            let others = self.owed.iter().filter(|(by, _)| Some(by.as_str()) != who);
            let mut asides = self.asides.iter().filter(|_| who.is_some());
            others.map(|(_, s)| s).any(|s| s.at(house, id)) || asides.any(|s| s.at(house, id))
        };
        let (id, how, item, held) = match ask {
            zone_ask::Ask::Take(id) => {
                let (at, how, item, held) = match is(*id) {
                    Some(Lies { item: None, .. }) => return Err(SPENT),
                    Some(Lies {
                        item: Some(item),
                        kept,
                        ..
                    }) => {
                        let slot = of.slots.iter().find(|s| s.id == *id).ok_or(NO_THING)?;
                        let how = How::Lifts {
                            item: item.clone(),
                            kept,
                        };
                        (&slot.at, how, item, kept)
                    }
                    None => {
                        let laid = of.things.get(id).ok_or(NO_THING)?;
                        (&laid.at, How::Takes, laid.r#ref.clone(), false)
                    }
                };
                if !stands.near(at) {
                    return Err(FAR);
                }
                if waits(*id) {
                    return Err(SPENT);
                }
                (*id, how, item, held)
            }
            zone_ask::Ask::Put(put) => {
                let mut slots = of.slots.iter();
                let slot = slots.find(|s| s.into == put.into && s.slot == put.slot);
                let slot = slot.ok_or(NO_THING)?;
                if !slot.refs.contains(&put.r#ref) {
                    return Err("that does not go there");
                }
                if !stands.near(&slot.at) {
                    return Err(FAR);
                }
                if is(put.into).is_some() || is(slot.id).is_some() {
                    return Err("something was there first");
                }
                if waits(put.into) || waits(slot.id) {
                    return Err("something was there first");
                }
                let how = How::Puts {
                    into: put.into,
                    item: put.r#ref.clone(),
                    kept: who.is_some(),
                };
                (slot.id, how, put.r#ref.clone(), false)
            }
        };
        Ok(Reached {
            shelved: Shelved {
                house: house.into(),
                id,
                how,
                until_ms: now_ms.saturating_add(BACK_MS),
            },
            item,
            held,
        })
    }

    /// Does what a guest asks, if it can be done, and returns the change.
    pub fn ask(&mut self, foot: Place, now_ms: i64, ask: &ZoneAsk) -> Option<ZoneThing> {
        let does = ask.ask.as_ref()?;
        let reached = self.reach(None, Stands::At(foot), &ask.house, does, now_ms);
        let shelved = reached.ok()?.shelved;
        let change = self.lays(&shelved);
        if self.files {
            self.asides.push(shelved);
        }
        change
    }

    fn lays(&mut self, shelved: &Shelved) -> Option<ZoneThing> {
        let (house, lies) = self.houses.get_mut(&shelved.house)?;
        let after = shelved.after();
        // One that is lifted was put down, and is told of as any that goes.
        let change = match after {
            Some(after) => {
                let change = house.change(shelved.id, Some(&after));
                lies.insert(shelved.id, after);
                change?
            }
            None => {
                lies.remove(&shelved.id);
                zone_thing::Change::Taken(shelved.id)
            }
        };
        Some(told(&shelved.house, change))
    }

    /// `who` did this, which is still to be written.
    pub fn owes(&mut self, who: &str, shelved: Shelved) {
        self.owed.push((who.into(), shelved));
    }

    /// These are in the file, the first of all that `who` did; `owed` unless they were dropped meanwhile.
    pub fn filed(&mut self, who: &str, all: &[Shelved], owed: bool) {
        for shelved in all {
            let change = self.lays(shelved);
            self.news.extend(change);
        }
        let mut left = if owed { all.len() } else { 0 };
        self.owed.retain(|(by, _)| {
            let goes = left > 0 && by == who;
            left -= usize::from(goes);
            !goes
        });
    }

    /// What `who` did and is not in the file did not happen.
    pub fn drops(&mut self, who: &str) {
        self.owed.retain(|(by, _)| by != who);
    }

    /// What guests did that is not in the file.
    pub fn asides(&self) -> Vec<Shelved> {
        self.asides.clone()
    }

    pub fn asided(&mut self, few: usize) {
        self.asides.drain(..few);
    }

    /// Has these be as the file has them.
    pub fn corrects(&mut self, all: Vec<Spot>) {
        for (key, id, is) in all {
            let Some((house, lies)) = self.houses.get_mut(&key) else {
                continue;
            };
            if lies.get(&id) == is.as_ref() {
                continue;
            }
            // One in a house that was built anew since may be nowhere now.
            let Some(change) = house.change(id, is.as_ref()) else {
                continue;
            };
            match is {
                Some(is) => _ = lies.insert(id, is),
                None => _ = lies.remove(&id),
            }
            self.news.push(told(&key, change));
        }
    }

    /// What others are to be told of since last asked.
    pub fn news(&mut self) -> Vec<ZoneThing> {
        std::mem::take(&mut self.news)
    }

    /// Lays out again what has been changed for long enough.
    pub fn back(&mut self, now_ms: i64) -> Vec<ZoneThing> {
        let mut out = Vec::new();
        for (key, (_, lies)) in &mut self.houses {
            lies.retain(|&id, l| {
                let old = l.until_ms <= now_ms;
                if old {
                    out.push(told(key, zone_thing::Change::Back(id)));
                }
                !old
            });
        }
        out
    }

    /// All that is not as it was laid out.
    pub fn all(&self) -> Vec<ZoneThing> {
        (self.houses.iter())
            .flat_map(|(key, (house, lies))| {
                (lies.iter())
                    .filter_map(|(&id, l)| house.change(id, Some(l)))
                    .map(|change| told(key, change))
            })
            .collect()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn asks(house: &str, ask: zone_ask::Ask) -> ZoneAsk {
        ZoneAsk {
            number: 1,
            house: house.into(),
            ask: Some(ask),
        }
    }

    /// A thing that is laid out: its house, id, what it is and where.
    pub fn laid() -> (String, u32, String, [f32; 3]) {
        let first = |(k, (h, _)): (&String, &(House, _))| {
            let (&id, l) = h.things.iter().next()?;
            Some((k.clone(), id, l.r#ref.clone(), l.at))
        };
        Things::default().houses.iter().find_map(first).unwrap()
    }

    /// Somewhere to put something: the house, what, what that is called there, and where.
    pub fn free() -> (String, ZonePut, u32, [f32; 3]) {
        let first = |(k, (h, _)): (&String, &(House, _))| {
            let s = h.slots.iter().find(|s| !s.refs.is_empty())?;
            let put = ZonePut {
                into: s.into,
                slot: s.slot,
                r#ref: s.refs[0].clone(),
            };
            Some((k.clone(), put, s.id, s.at))
        };
        Things::default().houses.iter().find_map(first).unwrap()
    }

    #[test]
    fn a_thing_is_taken_once_from_near_and_comes_back() {
        let mut t = Things::default();
        let (key, id, _, at) = laid();
        let take = asks(&key, zone_ask::Ask::Take(id));
        assert!(t.ask([at[0] + 5.0, at[1], at[2]], NOW, &take).is_none());
        assert!(t.ask(at, NOW, &take).is_some());
        assert!(t.ask(at, NOW + 1, &take).is_none());
        assert_eq!(t.all().len(), 1);
        assert!(t.back(NOW + BACK_MS - 1).is_empty());
        assert_eq!(t.back(NOW + BACK_MS).len(), 1);
        assert!(t.all().is_empty());
        assert!(t.ask(at, NOW + BACK_MS, &take).is_some());
        assert!(t.asides().is_empty(), "there is no file to tell");
    }

    #[test]
    fn a_place_takes_one_thing_that_fits_it() {
        let mut t = Things::default();
        let (key, put, id, at) = free();
        let sword = ZonePut {
            r#ref: "iron-sword".into(),
            ..put.clone()
        };
        let ask = asks(&key, zone_ask::Ask::Put(put));
        let odd = asks(&key, zone_ask::Ask::Put(sword));
        assert!(t.ask(at, NOW, &odd).is_none());
        assert!(t.ask(at, NOW, &ask).is_some());
        assert!(t.ask(at, NOW, &ask).is_none());
        let take = zone_ask::Ask::Take(id);
        assert!(t.ask(at, NOW, &asks(&key, take.clone())).is_some());
        assert!(t.all().is_empty());
        assert!(t.ask(at, NOW, &asks("nowhere", take)).is_none());
        assert!(t.ask([f32::NAN; 3], NOW, &ask).is_none());
    }

    #[test]
    fn nothing_put_down_is_called_as_something_laid_out() {
        for (key, (house, _)) in &Things::default().houses {
            for slot in &house.slots {
                assert!(!house.things.contains_key(&slot.id), "{key} {}", slot.id);
            }
        }
    }

    #[test]
    fn what_is_not_in_the_file_yet_is_told_to_nobody_and_nobody_elses() {
        let mut t = Things::of(Vec::new());
        let (key, id, item, at) = laid();
        let take = zone_ask::Ask::Take(id);
        let near = Stands::At(at);
        let got = t.reach(Some("ann"), near, &key, &take, NOW).unwrap();
        assert_eq!((&got.item, got.held), (&item, false));
        t.owes("ann", got.shelved.clone());
        assert!(t.all().is_empty() && t.news().is_empty());
        for who in [Some("ann"), Some("bob"), None] {
            assert!(t.reach(who, near, &key, &take, NOW).is_err(), "{who:?}");
        }
        t.drops("ann");
        assert!(t.reach(Some("bob"), near, &key, &take, NOW).is_ok());
        t.owes("bob", got.shelved.clone());
        t.filed("bob", &[got.shelved], true);
        assert!(t.owed.is_empty());
        assert_eq!((t.news().len(), t.all().len()), (1, 1));
        t.corrects(vec![(key.clone(), id, None)]);
        assert_eq!(t.news(), [told(&key, zone_thing::Change::Back(id))]);

        // A guest's is so at once for the next, and for one who is kept when it is written.
        let (key, put, id, at) = free();
        let near = Stands::At(at);
        t.ask(at, NOW, &asks(&key, zone_ask::Ask::Put(put)));
        let take = zone_ask::Ask::Take(id);
        assert!(t.reach(Some("ann"), near, &key, &take, NOW).is_err());
        assert!(t.reach(None, near, &key, &take, NOW).is_ok());
        t.asided(1);
        let got = t.reach(Some("ann"), near, &key, &take, NOW).unwrap();
        assert!(!got.held, "it came from nowhere");
    }

    #[test]
    fn nothing_is_put_into_what_is_gone_nor_reached_from_below() {
        let mut t = Things::default();
        let found = t.houses.iter().find_map(|(k, (h, _))| {
            let s =
                (h.slots.iter()).find(|s| !s.refs.is_empty() && h.things.contains_key(&s.into))?;
            Some((k.clone(), s.into, s.slot, s.refs[0].clone(), s.at))
        });
        let (key, id, _, at) = laid();
        let take = zone_ask::Ask::Take(id);
        for stands in [Stands::Nowhere, Stands::At([at[0], at[1] + 9.0, at[2]])] {
            assert!(t.reach(Some("a"), stands, &key, &take, NOW).is_err());
        }
        assert!(t.reach(Some("a"), Stands::Been, &key, &take, NOW).is_ok());
        let Some((key, into, slot, item, at)) = found else {
            return;
        };
        let put = zone_ask::Ask::Put(ZonePut {
            into,
            slot,
            r#ref: item,
        });
        let near = Stands::At(at);
        assert!(t.reach(Some("a"), near, &key, &put, NOW).is_ok());
        let gone = Lies {
            item: None,
            kept: false,
            until_ms: NOW + 1,
        };
        t.corrects(vec![(key.clone(), into, Some(gone))]);
        assert!(t.reach(Some("a"), near, &key, &put, NOW).is_err());
        assert!(t.reach(Some("a"), near, &key, &put, NOW + 1).is_ok());
    }
}
