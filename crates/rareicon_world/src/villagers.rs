//! Who lives in a village, and where each of them is at any hour.
//!
//! The people are `docs/npcdb` rows tagged `villager`: a row's
//! `works-at-<piece>` tag is the furniture its trade is worked at (or
//! `works-at-bridge`, a town's first bridge), a `person`'s `home_ref` keeps
//! them to the one place, and its
//! `routine` the hours of its day, each stop's `task` one of `work`, `square`,
//! `home` or `sleep`. Which building they work in, which bed is theirs and
//! where on the square they stand are worked out here from a settlement's
//! standing houses, so the server walks them and every client that hosts its
//! own world walks them by one rule.
//!
//! Where somebody is meant to be is a function of the world's clock, as a
//! tree's growth is: nothing about it is sent but where their body has got to.
//!
//! A row's `routine.walk_speed` is how fast they go between stops, and its
//! `flavor_text` what they say when spoken to: its `greet` lines, or its
//! `asleep` ones from their bed.

use std::cell::RefCell;
use std::sync::Arc;

use bevy_math::{IVec2, Vec2};
use kbve_proto::kbve::npc::v1::{NpcRegistry, Relation};
use once_cell::race::OnceBox;
use prost::Message;

use crate::chunk::TILE_SIZE;
use crate::clock::WorldTime;
use crate::estate::{self, Estate, Stamp, Town};
use crate::heart::Heart;
use crate::noise::{hash, unit};
use crate::settlement::{Lay, Offer, RowId, SettlementRow, standing};
use crate::sheet::NpcId;
use crate::sheet::WALK_SPEED;
use crate::spoken::Line;

use crate::structures::{FLIGHT, Furnish, House, Plan, Storey};

/// What a villager's hours are for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// At the furniture their trade is worked at.
    Work,
    /// About their settlement's square.
    Square,
    /// In their house, by its table or its hearth.
    Home,
    /// By their bed.
    Sleep,
    /// Gone to the nearest building of their place that offers this.
    Errand(Offer),
}

/// A service as a row's errand names it.
fn offer_of(name: &str) -> Option<Offer> {
    match name {
        "food" => Some(Offer::Food),
        "healing" => Some(Offer::Healing),
        "merchant" => Some(Offer::Merchant),
        "storage" => Some(Offer::Storage),
        "banker" => Some(Offer::Bank),
        _ => None,
    }
}

impl Doing {
    fn of(task: &str) -> Option<Doing> {
        match task {
            "work" => Some(Doing::Work),
            "square" => Some(Doing::Square),
            "home" => Some(Doing::Home),
            "sleep" => Some(Doing::Sleep),
            errand => errand
                .strip_prefix("errand-")
                .and_then(offer_of)
                .map(Doing::Errand),
        }
    }
}

/// Somewhere to stand, and on which floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// In world pixels.
    pub at: Vec2,
    /// Which floor of the house it is in.
    pub storey: Storey,
}

/// One villager row, as read.
struct Row {
    npc: NpcId,
    name: String,
    /// What it is called by after its name: its row's `role`, else a
    /// trade's own name; `None` for somebody with no trade.
    title: Option<String>,
    /// The piece its trade is worked at; `None` for somebody who only lives
    /// in a village.
    works_at: Option<String>,
    /// A bridge keeper who stands off its far end, by its `far-bank` tag.
    far_bank: bool,
    /// A bridge keeper who stands along its bank, not at its end, by its
    /// `along-the-bank` tag.
    along: bool,
    /// The buildings it is hired in before any other trade, by its
    /// `works-in-<building>` tags: a banker at the bank's counter, not a
    /// shopkeeper. Empty for a trade hired wherever its piece is.
    buildings: Vec<RowId>,
    /// Whether it is one particular person, called by its own name.
    person: bool,
    /// The one settlement it lives in, by its `person.home_ref`; `None` for a
    /// kind of somebody every place has.
    settles: Option<RowId>,
    /// Its spouse, parents, children and siblings, by its `person.kinship`:
    /// lodged under the same roof as theirs, or with them in a house of
    /// beds enough for all.
    household: Vec<NpcId>,
    /// What it sells at a stall, by its row's `sells-<item>` tags.
    sells: Vec<crate::items::ItemKey>,
    /// Whether a thief reckons it a noble, by its row's `mark-noble` tag.
    noble: bool,
    /// Of each, how many come back to its stall in a day: its `restocks-<n>`.
    restocks: f64,
    /// What it makes in the house it works in, by its `makes-` and `uses-`
    /// tags ([`crate::make`]).
    makes: Vec<crate::items::ItemKey>,
    /// How many it makes in a full day's work: its `makes-<n>`.
    makes_a_day: f64,
    /// What goes into each of `makes` ([`inputs_of`]).
    inputs: Vec<Vec<(crate::items::ItemKey, u16)>>,
    /// Everything any of `inputs` uses.
    uses: Vec<crate::items::ItemKey>,
    /// Makes from its beasts or the land, whatever a station's recipe for the
    /// same thing takes: its `uses-nothing`.
    uses_nothing: bool,
    /// The crops it sows in its farm's fields: its `grows-<plant>` tags.
    grows: Vec<crate::items::ItemKey>,
    /// What it goes out from its work to take from the land: its `fells`
    /// or `mines` tag.
    gathers: Option<Gathers>,
    /// Copper a day worked: its `wage-<n>`.
    wage: u64,
    /// Paid by its town's treasury rather than the house it works in: its
    /// `town-pays`.
    town_pays: bool,
    /// Works in the realm's capital, for the share of a place at its door
    /// who do: its `commutes`.
    commutes: bool,
    /// Each stop's hour and what the hours after it are for, in order.
    day: Vec<(f32, Doing)>,
    /// Which days are worked.
    rota: Rota,
    /// World pixels a second.
    speed: f32,
    greet: Vec<String>,
    asleep: Vec<String>,
    /// Its `kin` lines, each naming a housemate where it says `{kin}`.
    homely: Vec<String>,
}

/// Somebody who lives in a village.
#[derive(Clone)]
pub struct Villager {
    /// Their number in the world, the same on both ends: what their look and
    /// their own rolls are drawn from.
    pub nth: u16,
    /// Their row.
    pub npc: NpcId,
    /// The settlement they live in.
    pub settlement: RowId,
    /// What they are called.
    pub name: &'static str,
    /// The house they work in, if they have a trade.
    pub works_in: Option<u16>,
    /// The house they sleep in.
    pub lives_in: u16,
    /// Where they work, if they have a trade.
    pub station: Option<Spot>,
    /// The door in the realm's capital they work at, if they commute there
    /// ([`crate::commute`]).
    pub commute: Option<Spot>,
    /// Where they are when they are at home.
    pub home: Spot,
    /// Where they sleep.
    pub bed: Spot,
    /// How fast they walk, in world pixels a second.
    pub speed: f32,
    /// The tiles of their settlement's square that nothing stands on.
    square: Arc<[IVec2]>,
    /// Where an errand for each service takes them: the nearest building of
    /// their place offering it.
    errands: Vec<(Offer, Spot)>,
    day: &'static [(f32, Doing)],
    rota: Rota,
    greet: &'static [String],
    asleep: &'static [String],
    /// Their `kin` lines, each naming a housemate, said among their
    /// greetings; empty for somebody nobody shares a roof with.
    homely: Arc<[Line]>,
    /// Everybody of their place, them included, by number and day: who else
    /// may be on the square, for gathering into circles of talk.
    neighbours: Arc<[Neighbour]>,
    /// The place's market pitches that are let, for going shopping at.
    stalls: Arc<[crate::settlement::Prop]>,
}

/// One of a place's people as the square sees them.
#[derive(Clone, Copy, Debug)]
struct Neighbour {
    nth: u16,
    day: &'static [(f32, Doing)],
    rota: Rota,
}

/// How far either side of a stop's hour a villager sets off, in hours: enough
/// that a square does not empty in one tick.
const STAGGER: f32 = 0.75;

/// How many times a day somebody on the square picks somewhere else on it.
const SQUARE_MOVES: f64 = 96.0;

/// How many times a day somebody spoken to picks another of their lines.
const LINE_MOVES: f64 = 288.0;

const STAGGER_SALT: IVec2 = IVec2::new(5419, 2671);
const SQUARE_SALT: IVec2 = IVec2::new(8317, 1153);
const LINE_SALT: IVec2 = IVec2::new(2203, 6481);

/// How many times a day the square's talk breaks up and gathers again: once a
/// game hour, long enough to walk over and stand a while.
const CHAT_MOVES: f64 = 24.0;

/// How likely somebody on the square is to join a circle rather than wander.
const JOINS: f32 = 0.7;

/// The fewest and most a circle is dealt.
const FEWEST: usize = 2;
const MOST: usize = 4;

/// World units from a circle's middle its people stand, and how much either
/// way of that one stands: a ring, not drawn with compasses.
const RING: f32 = 15.0;
const RING_SLACK: f32 = 4.0;

/// Radians either way of an even share of the ring each stands at.
const ANGLE_SLACK: f32 = 0.35;

/// How likely somebody joining in on the square goes shopping at an open stall
/// instead, and how many stand at one stall's counter at once.
const SHOPS: f32 = 0.3;
const AT_A_COUNTER: usize = 3;

/// Tiles out from a stall's middle a shopper stands, across the keeper, and
/// either way along its counter.
const SHOPS_FROM: f32 = 2.2;
const ALONG_COUNTER: [f32; AT_A_COUNTER] = [0.0, 0.75, -0.75];

/// Circles kept, a square and an hour each.
const CIRCLES_KEPT: usize = 64;

const CHAT_SALT: IVec2 = IVec2::new(5153, 2477);
const KEEPER_SALT: IVec2 = IVec2::new(7741, 3307);

/// A circle of talk somebody stands in on the square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chat {
    /// The middle they stand round.
    pub middle: Vec2,
    /// Where on its ring they stand.
    pub at: Vec2,
    /// Whether it is a stall's counter they stand at, its keeper the middle.
    pub shopping: bool,
}

/// Who stands where in the circles of one square for one hour, by number, and
/// what with.
type Circles = Arc<std::collections::HashMap<u16, (Chat, With)>>;

/// Every neighbourhood's circles, for every thread. Each holds its
/// neighbourhood, so the address it is found by cannot be another's.
type Dealt = std::collections::HashMap<(usize, i32), (Arc<[Neighbour]>, Circles)>;
static DEALT: std::sync::Mutex<Option<Dealt>> = std::sync::Mutex::new(None);

/// The circles `villager`'s neighbourhood is dealt into for `turn`.
fn dealt_circles(villager: &Villager, turn: i32) -> Circles {
    let key = (villager.neighbours.as_ptr() as usize, turn);
    let held = |dealt: &Option<Dealt>| {
        dealt
            .as_ref()?
            .get(&key)
            .filter(|(of, _)| Arc::ptr_eq(of, &villager.neighbours))
            .map(|(_, circles)| circles.clone())
    };
    // Never waited on: held elsewhere, they are dealt again and not kept.
    if let Some(circles) = DEALT.try_lock().ok().and_then(|dealt| held(&dealt)) {
        return circles;
    }
    let made = circles(
        &villager.square,
        &villager.stalls,
        &villager.neighbours,
        turn,
    );
    let Ok(mut dealt) = DEALT.try_lock() else {
        return made;
    };
    let dealt = dealt.get_or_insert_with(Dealt::new);
    if dealt.len() >= CIRCLES_KEPT {
        dealt.retain(|(_, dealt_for), _| *dealt_for == turn);
    }
    if dealt.len() >= CIRCLES_KEPT {
        dealt.clear();
    }
    dealt.insert(key, (villager.neighbours.clone(), made.clone()));
    made
}

/// What somebody on the square stands with: a circle of everybody numbered,
/// or a stall's keeper.
#[derive(Clone, Debug)]
enum With {
    Circle(Arc<[u16]>),
    Stall(usize),
}

/// The square's people at the start of hour `turn` dealt into circles.
///
/// Those on the square as the hour began are shuffled by it; some wander
/// rather than join; the rest are dealt round in circles of two to four, and
/// a last one left over joins the circle before it rather than standing
/// alone. Each circle stands round a tile of the square, its people an even
/// share of the ring apart and a little either way of it.
fn circles(
    square: &[IVec2],
    stalls: &[crate::settlement::Prop],
    neighbours: &[Neighbour],
    turn: i32,
) -> Circles {
    let began = WorldTime {
        elapsed: f64::from(turn) / CHAT_MOVES * crate::clock::DAY_SECONDS,
    };
    let roll = |a: i32, b: i32| hash(IVec2::new(a, b) + CHAT_SALT + IVec2::new(0, turn));
    let mut gathering: Vec<u16> = neighbours
        .iter()
        .filter(|folk| doing_of(folk.nth, folk.day, folk.rota, began) == Doing::Square)
        .filter(|folk| unit(roll(i32::from(folk.nth), 0)) < JOINS)
        .map(|folk| folk.nth)
        .collect();
    gathering.sort_by_key(|nth| roll(i32::from(*nth), 1));
    let mut placed = std::collections::HashMap::new();
    if square.is_empty() {
        return Arc::new(placed);
    }
    // Some go shopping first, a few to a counter, at a stall open as the hour
    // began; the rest are dealt into circles.
    let open: Vec<usize> = (0..stalls.len())
        .filter(|stall| stall_open(&stalls[*stall], began))
        .collect();
    let mut at_counter = vec![0; stalls.len()];
    let tile = TILE_SIZE as f32;
    gathering.retain(|nth| {
        let me = i32::from(*nth);
        if open.is_empty() || unit(roll(me, 7)) >= SHOPS {
            return true;
        }
        let stall = open[roll(me, 8) as usize % open.len()];
        let Some(slot) = ALONG_COUNTER.get(at_counter[stall]) else {
            return true;
        };
        at_counter[stall] += 1;
        let prop = &stalls[stall];
        let front = front_of(&prop.piece);
        let keeper = (prop.at + front * KEEPS_OUT) * tile;
        let at = (prop.at + front * SHOPS_FROM + front.perp() * *slot) * tile;
        placed.insert(
            *nth,
            (
                Chat {
                    middle: keeper,
                    at,
                    shopping: true,
                },
                With::Stall(stall),
            ),
        );
        false
    });
    let mut circle = 0;
    let mut left = gathering.as_slice();
    while left.len() >= FEWEST {
        let mut size = FEWEST + roll(circle, 2) as usize % (MOST - FEWEST + 1);
        size = size.min(left.len());
        if left.len() - size == 1 {
            size += 1;
        }
        let (members, rest) = left.split_at(size);
        let all = With::Circle(members.into());
        let middle = middle(square[roll(circle, 3) as usize % square.len()]);
        let turned = unit(roll(circle, 4)) * std::f32::consts::TAU;
        for (seat, nth) in members.iter().enumerate() {
            let me = i32::from(*nth);
            let share = std::f32::consts::TAU / members.len() as f32;
            let angle =
                turned + share * seat as f32 + (unit(roll(me, 5)) - 0.5) * 2.0 * ANGLE_SLACK;
            let out = RING + (unit(roll(me, 6)) - 0.5) * 2.0 * RING_SLACK;
            let at = [1.0, 0.6]
                .into_iter()
                .map(|reach| middle + Vec2::from_angle(angle) * out * reach)
                .find(|at| square.contains(&crate::chunk::world_to_tile(*at)))
                .unwrap_or(middle + Vec2::from_angle(angle) * RING * 0.4);
            placed.insert(
                *nth,
                (
                    Chat {
                        middle,
                        at,
                        shopping: false,
                    },
                    all.clone(),
                ),
            );
        }
        left = rest;
        circle += 1;
    }
    Arc::new(placed)
}

/// What the villager numbered `nth` with `day` is doing at `now`.
fn doing_of(nth: u16, day: &[(f32, Doing)], rota: Rota, now: WorldTime) -> Doing {
    let lag = stagger(nth);
    let hour = (now.clock() * 24.0 - lag).rem_euclid(24.0);
    let doing = day
        .iter()
        .rev()
        .find(|(starts, _)| *starts <= hour)
        .or(day.last())
        .map_or(Doing::Home, |(_, doing)| *doing);
    match doing {
        Doing::Work if !rota.works(nth, now.days().floor() as i64) => Doing::Square,
        doing => doing,
    }
}

/// Hours after each stop's the one numbered `nth` moves on from it.
pub(crate) fn stagger(nth: u16) -> f32 {
    (unit(hash(IVec2::new(i32::from(nth), 0) + STAGGER_SALT)) - 0.5) * STAGGER
}

/// Which days somebody works: so many on, then so many off, each of a row a
/// day along from the one numbered before them. None off, every day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rota {
    /// Days worked in a turn of it.
    pub on: u32,
    /// Days off after them.
    pub off: u32,
}

impl Rota {
    /// Whether the `nth` works the day numbered `day`.
    pub fn works(self, nth: u16, day: i64) -> bool {
        if self.off == 0 {
            return true;
        }
        let turn = i64::from(self.on + self.off);
        (day + i64::from(nth)).rem_euclid(turn) < i64::from(self.on)
    }

    /// How many of the days numbered `0..day` the `nth` works.
    pub fn days_on_before(self, nth: u16, day: i64) -> i64 {
        let day = day.max(0);
        if self.off == 0 {
            return day;
        }
        let turn = i64::from(self.on + self.off);
        let whole = day / turn;
        let rest = (whole * turn..day)
            .filter(|day| self.works(nth, *day))
            .count() as i64;
        whole * i64::from(self.on) + rest
    }
}

/// World units within which a villager sees a creature hostile to the realm
/// and runs from it: eight tiles, about a street.
pub const SEES_A_FOE: f32 = 8.0 * TILE_SIZE as f32;

/// World units within which a villager hears the alarm raised over a foe
/// somebody else saw: twenty tiles, a neighbourhood.
pub const HEARS_THE_ALARM: f32 = 20.0 * TILE_SIZE as f32;

/// How much faster than their walk a villager runs for shelter.
pub const RUNS: f32 = 1.8;

/// The foes a villager has taken fright at since they were last calm, each
/// costing their heart once seen and once heard of.
#[derive(Clone, Debug, PartialEq)]
pub struct Frights<F> {
    seen: Vec<F>,
    heard: Vec<F>,
}

impl<F> Default for Frights<F> {
    fn default() -> Self {
        Frights {
            seen: Vec::new(),
            heard: Vec::new(),
        }
    }
}

impl<F> Frights<F> {
    /// Whether they have been calm since the last.
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty() && self.heard.is_empty()
    }
}

/// A villager at `at` frightened by the foe `seen` and how far off, and by the
/// alarms raised over foes: each one new to them drains `heart`, and while
/// any is about it does not mend. Whether the heart is broken: to shelter.
pub fn frighten<F: Copy + PartialEq>(
    heart: &mut Heart,
    frights: &mut Frights<F>,
    at: Vec2,
    seen: Option<(F, f32)>,
    alarms: &[(F, Vec2)],
) -> bool {
    let seen = seen
        .filter(|(_, away)| *away <= SEES_A_FOE)
        .map(|(foe, _)| foe);
    let mut about = seen.is_some();
    if let Some(foe) = seen
        && !frights.seen.contains(&foe)
    {
        heart.sighted();
        frights.seen.push(foe);
    }
    for (foe, alarm) in alarms {
        if alarm.distance_squared(at) > HEARS_THE_ALARM * HEARS_THE_ALARM {
            continue;
        }
        about = true;
        if !frights.seen.contains(foe) && !frights.heard.contains(foe) {
            heart.alarmed();
            frights.heard.push(*foe);
        }
    }
    if about {
        heart.unsettled();
    } else if heart.calm() {
        frights.seen.clear();
        frights.heard.clear();
    }
    heart.broken()
}

impl Villager {
    /// Whether they work in the house `key`: by its number, and for a
    /// generated house in its region too, which a number alone repeats.
    pub fn works_at(&self, key: crate::structures::HouseKey) -> bool {
        self.works_in == Some(key.id)
            && key.region.is_none_or(|region| {
                crate::settle::region_of(crate::chunk::world_to_tile(self.home.at)) == region
            })
    }

    /// Whether they live in the house `key`, by the same rule as
    /// [`Villager::works_at`].
    pub fn lives_at(&self, key: crate::structures::HouseKey) -> bool {
        self.lives_in == key.id
            && key.region.is_none_or(|region| {
                crate::settle::region_of(crate::chunk::world_to_tile(self.home.at)) == region
            })
    }

    /// Where they run to when a foe comes: their own door.
    pub fn shelter(&self) -> Spot {
        self.home
    }

    /// The house they live in as everything kept about it is keyed: a
    /// generated house in the region their home stands in.
    pub fn home_key(&self) -> crate::structures::HouseKey {
        let tile = crate::chunk::world_to_tile(self.home.at);
        crate::structures::HouseKey {
            id: self.lives_in,
            region: crate::generated::key_of(self.lives_in, tile).map(|lot| lot.region),
        }
    }

    /// Which days they work.
    pub fn rota(&self) -> Rota {
        self.rota
    }

    /// Their day: each stop's hour and what the hours after it are for.
    pub fn routine(&self) -> &'static [(f32, Doing)] {
        self.day
    }

    /// What they are doing at `now`. Before their first stop of the day they
    /// are still at their last one of the day before.
    pub fn doing(&self, now: WorldTime) -> Doing {
        doing_of(self.nth, self.day, self.rota, now)
    }

    /// Where they mean to be at `now`.
    pub fn goal(&self, now: WorldTime) -> Spot {
        match crate::commute::whereabouts(self, now) {
            crate::commute::Whereabouts::Away(stage) => {
                return Spot {
                    at: stage.at(),
                    storey: stage.storey(),
                };
            }
            crate::commute::Whereabouts::AtWork(work) => return work,
            crate::commute::Whereabouts::Home => {}
        }
        match self.doing(now) {
            Doing::Work => self.station.unwrap_or(self.home),
            Doing::Square => self.about_the_square(now).unwrap_or(self.home),
            Doing::Home => self.home,
            Doing::Sleep => self.bed,
            Doing::Errand(offer) => self
                .errands
                .iter()
                .find(|(had, _)| *had == offer)
                .map_or(self.home, |(_, spot)| *spot),
        }
    }

    /// What they say to somebody who speaks to them at `now`: a line of their
    /// row's, rolled off the clock so that asking twice in a breath gets the
    /// same answer and asking later may not. From their bed they answer with
    /// an `asleep` line if their row has one.
    pub fn says(&self, now: WorldTime) -> Option<Line> {
        let turn = (now.days() * LINE_MOVES).floor() as i32;
        let roll = hash(IVec2::new(i32::from(self.nth), turn) + LINE_SALT) as usize;
        if self.doing(now) == Doing::Sleep && !self.asleep.is_empty() {
            return Some(Line::row(
                self.npc.slug(),
                "asleep",
                roll % self.asleep.len(),
            ));
        }
        let all = self.greet.len() + self.homely.len();
        if all == 0 {
            return None;
        }
        Some(match roll % all {
            nth if nth < self.greet.len() => Line::row(self.npc.slug(), "greet", nth),
            nth => self.homely[nth - self.greet.len()].clone(),
        })
    }

    /// The circle of talk they stand in on the square at `now`, if they are
    /// on it and were dealt into one this hour.
    pub fn chat(&self, now: WorldTime) -> Option<Chat> {
        if self.doing(now) != Doing::Square || self.square.is_empty() {
            return None;
        }
        let turn = (now.days() * CHAT_MOVES).floor() as i32;
        let dealt = dealt_circles(self, turn);
        let (chat, with) = dealt.get(&self.nth)?;
        let stays = match with {
            // Not left talking to nobody once the rest have gone about their day.
            With::Circle(members) => {
                members
                    .iter()
                    .filter_map(|nth| self.neighbours.iter().find(|folk| folk.nth == *nth))
                    .filter(|folk| doing_of(folk.nth, folk.day, folk.rota, now) == Doing::Square)
                    .count()
                    >= FEWEST
            }
            // Nor at a counter its keeper has shut.
            With::Stall(stall) => self
                .stalls
                .get(*stall)
                .is_some_and(|prop| stall_open(prop, now)),
        };
        stays.then_some(*chat)
    }

    /// Their place in a circle of talk, or else a free tile of the square, a
    /// different one every so often and a different one for everybody.
    fn about_the_square(&self, now: WorldTime) -> Option<Spot> {
        if self.square.is_empty() {
            return None;
        }
        if let Some(chat) = self.chat(now) {
            return Some(Spot {
                at: chat.at,
                storey: Storey::GROUND,
            });
        }
        // Each on a beat of their own, so a square full of people does not
        // all set off for a new tile at once.
        let phase = f64::from(unit(hash(IVec2::new(i32::from(self.nth), 1) + SQUARE_SALT)));
        let turn = (now.days() * SQUARE_MOVES + phase).floor() as i32;
        let roll = hash(IVec2::new(i32::from(self.nth), turn) + SQUARE_SALT);
        let tile = self.square[roll as usize % self.square.len()];
        Some(Spot {
            at: middle(tile),
            storey: Storey::GROUND,
        })
    }
}

/// Every villager in the world, in settlement then house order, as the
/// estate this thread reads stands their houses: peopled once for the rows,
/// and again once for each change, so the baker works wherever the
/// oven is now.
pub fn villagers() -> Arc<[Villager]> {
    static ROWS: OnceBox<Arc<[Villager]>> = OnceBox::new();
    static CHANGED: crate::memo::Stamped<Arc<[Villager]>> = crate::memo::Stamped::new();
    thread_local! {
        static KEPT: RefCell<Option<(Stamp, Arc<[Villager]>)>> = const { RefCell::new(None) };
    }
    let stamp = estate::stamp();
    if stamp.is_rows() {
        return ROWS
            .get_or_init(|| Box::new(estate::scoped(Estate::rows(), || settle(rows()).into())))
            .clone();
    }
    CHANGED.recall(&KEPT, stamp, || settle(rows()).into())
}

fn rows() -> &'static [Row] {
    static ROWS: OnceBox<Vec<Row>> = OnceBox::new();
    ROWS.get_or_init(|| {
        let registry =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        let mut rows: Vec<Row> = registry
            .npcs
            .iter()
            .filter(|npc| crate::sheet::ours(npc) && npc.tags.iter().any(|tag| tag == "villager"))
            .map(|npc| Row {
                npc: NpcId::of(&npc.r#ref),
                name: npc.name.clone(),
                title: npc.role.clone().or_else(|| {
                    npc.tags
                        .iter()
                        .any(|tag| tag.starts_with("works-at-"))
                        .then(|| npc.name.clone())
                }),
                works_at: npc
                    .tags
                    .iter()
                    .find_map(|tag| tag.strip_prefix("works-at-"))
                    .map(str::to_string),
                far_bank: npc.tags.iter().any(|tag| tag == "far-bank"),
                along: npc.tags.iter().any(|tag| tag == "along-the-bank"),
                buildings: npc
                    .tags
                    .iter()
                    .filter_map(|tag| tag.strip_prefix("works-in-"))
                    .map(RowId::of)
                    .collect(),
                person: npc.person.is_some(),
                settles: npc
                    .person
                    .as_ref()
                    .and_then(|person| person.home_ref.as_deref())
                    .map(RowId::of),
                household: npc
                    .person
                    .iter()
                    .flat_map(|person| &person.kinship)
                    .filter(|tie| {
                        matches!(
                            tie.relation(),
                            Relation::Spouse
                                | Relation::Parent
                                | Relation::Child
                                | Relation::Sibling
                        )
                    })
                    .map(|tie| NpcId::of(&tie.r#ref))
                    .collect(),
                sells: npc
                    .tags
                    .iter()
                    .filter_map(|tag| tag.strip_prefix("sells-"))
                    .filter_map(crate::items::key_of)
                    .collect(),
                noble: npc.tags.iter().any(|tag| tag == "mark-noble"),
                restocks: npc
                    .tags
                    .iter()
                    .find_map(|tag| tag.strip_prefix("restocks-")?.parse().ok())
                    .unwrap_or(crate::stock::STALL_RESTOCKS),
                makes: npc
                    .tags
                    .iter()
                    .filter_map(|tag| tag.strip_prefix("makes-"))
                    .filter_map(crate::items::key_of)
                    .collect(),
                makes_a_day: npc
                    .tags
                    .iter()
                    .find_map(|tag| tag.strip_prefix("makes-")?.parse().ok())
                    .unwrap_or(0.0),
                uses: npc
                    .tags
                    .iter()
                    .filter_map(|tag| tag.strip_prefix("uses-"))
                    .filter_map(crate::items::key_of)
                    .collect(),
                uses_nothing: npc.tags.iter().any(|tag| tag == "uses-nothing"),
                grows: npc
                    .tags
                    .iter()
                    .filter_map(|tag| tag.strip_prefix("grows-"))
                    .filter_map(crate::items::key_of)
                    .collect(),
                gathers: npc.tags.iter().find_map(|tag| match tag.as_str() {
                    "fells" => Some(Gathers::Fells),
                    "mines" => Some(Gathers::Mines),
                    "fishes" => Some(Gathers::Fishes),
                    _ => None,
                }),
                wage: npc
                    .tags
                    .iter()
                    .find_map(|tag| tag.strip_prefix("wage-")?.parse().ok())
                    .unwrap_or(0),
                town_pays: npc.tags.iter().any(|tag| tag == "town-pays"),
                commutes: npc.tags.iter().any(|tag| tag == "commutes"),
                day: npc
                    .routine
                    .iter()
                    .flat_map(|routine| &routine.stops)
                    .filter_map(|stop| Some((stop.hour, Doing::of(stop.task.as_deref()?)?)))
                    .collect(),
                rota: npc
                    .routine
                    .as_ref()
                    .map_or_else(Rota::default, |routine| Rota {
                        on: routine.days_on.unwrap_or(0),
                        off: routine.days_off.unwrap_or(0),
                    }),
                speed: npc
                    .routine
                    .as_ref()
                    .and_then(|routine| routine.walk_speed)
                    .map_or(WALK_SPEED, |metres| metres * PER_METRE),
                greet: lines(npc, "greet"),
                homely: lines(npc, "kin"),
                asleep: lines(npc, "asleep"),
                inputs: Vec::new(),
            })
            .collect();
        for row in &mut rows {
            row.inputs = if row.uses_nothing {
                vec![Vec::new(); row.makes.len()]
            } else {
                inputs_of(row.works_at.as_deref(), &row.makes, &row.uses)
            };
            row.uses = row.inputs.iter().flatten().map(|(key, _)| *key).collect();
            row.uses.sort_by_key(|key| key.0);
            row.uses.dedup();
        }
        Box::new(rows)
    })
}

/// What goes into each of `makes` at the piece `works_at`: the ProfessionDB
/// recipe that piece makes it by, as a player at it would, else any
/// station's recipe for it, else one of each of `uses`.
fn inputs_of(
    works_at: Option<&str>,
    makes: &[crate::items::ItemKey],
    uses: &[crate::items::ItemKey],
) -> Vec<Vec<(crate::items::ItemKey, u16)>> {
    let pays = |recipe: &crate::craft::Recipe, made: crate::items::ItemKey| {
        crate::yields::sure(&recipe.action).is_some_and(|(key, _)| key == made)
    };
    makes
        .iter()
        .map(|made| {
            works_at
                .and_then(|piece| {
                    crate::craft::offered_by(piece).find(|recipe| pays(recipe, *made))
                })
                .or_else(|| {
                    crate::craft::recipes()
                        .iter()
                        .find(|recipe| pays(recipe, *made))
                })
                .map_or_else(
                    || uses.iter().map(|key| (*key, 1)).collect(),
                    |recipe| recipe.inputs.clone(),
                )
        })
        .collect()
}

/// Whether `npc` is a row tagged `villager`: somebody with a purse about
/// them as they go about the village.
pub fn carries_purse(npc: NpcId) -> bool {
    rows().iter().any(|row| row.npc == npc)
}

/// Whether the authority answers a body of `npc` spoken to: a villager or an
/// airship hand does, a squad does not.
pub fn answers(npc: NpcId) -> bool {
    carries_purse(npc) || crate::crew::raised_from().is_some_and(|(crew, _)| crew == npc)
}

/// Whether `npc`'s row is `mark-noble`: a purse worth a thief's best hand.
pub fn is_noble(npc: NpcId) -> bool {
    rows().iter().any(|row| row.npc == npc && row.noble)
}

/// Whether `npc`'s row has a line for whoever speaks to them.
pub fn talks(npc: NpcId) -> bool {
    rows()
        .iter()
        .any(|row| row.npc == npc && !(row.greet.is_empty() && row.asleep.is_empty()))
}

/// World pixels to a metre: a tile is a metre, across or up.
const PER_METRE: f32 = TILE_SIZE as f32;

/// Every line of a row's said in the situation `trigger`.
fn lines(npc: &kbve_proto::kbve::npc::v1::Npc, trigger: &str) -> Vec<String> {
    npc.flavor_text
        .iter()
        .filter(|pool| pool.trigger == trigger)
        .flat_map(|pool| pool.messages.iter().cloned())
        .collect()
}

/// What a row says among its own kind standing about, rather than to a
/// player: its `chatter` lines, empty for a row that has none.
pub fn small_talk(npc: NpcId) -> &'static [String] {
    static SAID: OnceBox<std::collections::HashMap<NpcId, Vec<String>>> = OnceBox::new();
    SAID.get_or_init(|| {
        let registry =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        Box::new(
            registry
                .npcs
                .iter()
                .map(|npc| (NpcId::of(&npc.r#ref), lines(npc, "chatter")))
                .filter(|(_, said)| !said.is_empty())
                .collect(),
        )
    })
    .get(&npc)
    .map_or(&[], Vec::as_slice)
}

/// The middle of `tile`, in world pixels.
pub(crate) fn middle(tile: IVec2) -> Vec2 {
    (tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
}

/// A tile of a house's plan as a spot in the world.
fn spot(house: &House, tile: IVec2, storey: u8) -> Spot {
    Spot {
        at: middle(house.corner + tile),
        storey: Storey(storey),
    }
}

/// The free tile beside a piece of furniture a body stands on to use it:
/// behind it first, which is the far side from a door on the south wall, and
/// then in front and to either side. Free is in a room and with nothing
/// standing on it, a stair included.
fn beside(plan: &Plan, piece: &Furnish) -> Option<IVec2> {
    let taken = |tile: IVec2| {
        plan.furnish
            .iter()
            .any(|other| other.storey == piece.storey && other.tile == tile)
            || plan.stairs.iter().any(|stair| {
                stair.from == piece.storey
                    && (0..FLIGHT).any(|k| stair.foot + stair.climbs.out() * k == tile)
            })
    };
    let roomy = |tile: IVec2| {
        plan.rooms.iter().any(|room| {
            room.storey == piece.storey
                && tile.cmpge(room.low).all()
                && tile.cmplt(room.low + room.size).all()
        })
    };
    [IVec2::Y, IVec2::NEG_Y, IVec2::X, IVec2::NEG_X]
        .into_iter()
        .map(|way| piece.tile + way)
        .find(|tile| roomy(*tile) && !taken(*tile))
}

/// Where somebody stands to use the first `piece` that matches, if a house
/// has one with room beside it, in an infirmary or out of one as `tending`
/// says: an infirmary is the wounded's, and a trade hired to its beds, or a
/// household at home round its table, put people in them.
fn at_piece(house: &House, tending: bool, piece: impl Fn(&str) -> bool) -> Option<Spot> {
    house
        .plan
        .furnish
        .iter()
        .filter(|furnish| piece(furnish.piece))
        .filter(|furnish| house.plan.tends_at(furnish.storey, furnish.tile) == tending)
        .find_map(|furnish| {
            beside(house.plan, furnish).map(|tile| spot(house, tile, furnish.storey))
        })
}

/// Every bed in a house a household sleeps in, as the spot beside its head:
/// not an infirmary's, which are the wounded's.
fn beds(house: &House) -> Vec<Spot> {
    beds_where(house, false)
}

#[cfg(test)]
pub(crate) fn sleepers_beds(house: &House) -> Vec<Spot> {
    beds(house)
}

/// Every bed of an infirmary in a house, as the spot beside its head.
pub fn sickbeds(house: &House) -> Vec<Spot> {
    beds_where(house, true)
}

fn beds_where(house: &House, tending: bool) -> Vec<Spot> {
    house
        .plan
        .furnish
        .iter()
        .filter(|furnish| furnish.piece.starts_with("bed_head"))
        .filter(|furnish| house.plan.tends_at(furnish.storey, furnish.tile) == tending)
        .filter_map(|furnish| {
            beside(house.plan, furnish).map(|tile| spot(house, tile, furnish.storey))
        })
        .collect()
}

/// Whether `piece`, as a turned plan names it, is `written` as a row names
/// it: a plan turned to its lot's facing names a piece by the wall it backs
/// onto or the axis it lies along, and a row's `works-at-` tag names it as it
/// stands in a plan facing south.
/// How far in front of a stall's middle its keeper stands, in tiles: clear
/// of its counter.
const KEEPS_OUT: f32 = 0.95;

/// The way a piece laid as `piece` opens, by the side its name ends in: a
/// stall's counter faces it.
pub fn front_of(piece: &str) -> Vec2 {
    match piece.rsplit('_').next() {
        Some("n") => Vec2::Y,
        Some("e") => Vec2::X,
        Some("w") => Vec2::NEG_X,
        _ => Vec2::NEG_Y,
    }
}

/// Whether a piece laid out on the ground is a pitch somebody keeps: a stall.
/// A tanning rack or a cart in a yard is only something to look at, whoever's
/// trade is worked at its like indoors.
fn pitched(prop: &crate::settlement::Prop) -> bool {
    crate::furnished::sold_over(&prop.piece)
}

/// Whether a pitch is let: most are, and the rest stand closed all day, so a
/// market is never a full row of the same open stall. A trade's own counter,
/// a stall by a name of its own, is always let: it is the one in its building.
pub fn let_out(prop: &crate::settlement::Prop) -> bool {
    if !is_piece(&prop.piece, "stall") {
        return true;
    }
    let at = prop.at.to_array().map(|v| (v * 2.0).round() as i64);
    let hash = (at[0].wrapping_mul(73_856_093) ^ at[1].wrapping_mul(19_349_663)) as u64;
    !hash.is_multiple_of(LET_OF)
}

/// Whether the stall laid as `prop` is open at `now`: let, and in the hours
/// its keeper's row works. Read off the row rather than the keeper, so a
/// stall is drawn the same by a client that has not peopled its place.
pub fn stall_open(prop: &crate::settlement::Prop, now: WorldTime) -> bool {
    stall_hours(prop).is_some_and(|hours| hours.open(now))
}

/// The day of whoever keeps a stall: what [`stall_open`] reads it by.
#[derive(Clone, Copy, Debug)]
pub struct StallHours(&'static [(f32, Doing)]);

impl StallHours {
    /// Whether its keeper is at work at `now`.
    pub fn open(self, now: WorldTime) -> bool {
        let hour = (now.clock() * 24.0).rem_euclid(24.0);
        self.0
            .iter()
            .rev()
            .find(|(starts, _)| *starts <= hour)
            .or(self.0.last())
            .is_some_and(|(_, doing)| *doing == Doing::Work)
    }
}

/// The hours of the stall laid as `prop`, none at a pitch nobody keeps: for
/// asking once and keeping, as who keeps a stall never changes.
pub fn stall_hours(prop: &crate::settlement::Prop) -> Option<StallHours> {
    kept_by(rows(), prop).map(|row| StallHours(&row.day))
}

/// Which of `rows` keeps the stall laid as `prop`: of those worked at a
/// stall, one chosen by where it stands, so a market has more than one kind
/// of stall and each is the same kind everywhere it is asked. None at a pitch
/// that is not let.
fn kept_by<'a>(rows: &'a [Row], prop: &crate::settlement::Prop) -> Option<&'a Row> {
    if !pitched(prop) || !let_out(prop) {
        return None;
    }
    let keeps = |row: &&Row| {
        row.works_at
            .as_deref()
            .is_some_and(|piece| is_piece(&prop.piece, piece))
    };
    let keepers = rows.iter().filter(keeps).count();
    if keepers == 0 {
        return None;
    }
    let at = (prop.at * 2.0).round().as_ivec2();
    rows.iter()
        .filter(keeps)
        .nth(hash(at + KEEPER_SALT) as usize % keepers)
}

/// What `npc`'s trade makes, if its row says it makes anything.
pub fn recipe(npc: NpcId) -> Option<crate::make::Recipe> {
    rows()
        .iter()
        .find(|row| row.npc == npc && !row.makes.is_empty() && row.makes_a_day > 0.0)
        .map(|row| crate::make::Recipe {
            makes: &row.makes,
            per_day: row.makes_a_day,
            inputs: &row.inputs,
            uses: &row.uses,
        })
}

/// The crops `npc`'s row sows in its farm's fields.
pub fn grows(npc: NpcId) -> &'static [crate::items::ItemKey] {
    rows()
        .iter()
        .find(|row| row.npc == npc)
        .map_or(&[], |row| row.grows.as_slice())
}

/// Copper `npc`'s row is paid for a day worked, or a day's labour for one
/// with no trade.
pub fn wage(npc: NpcId) -> u64 {
    rows()
        .iter()
        .find(|row| row.npc == npc)
        .map_or(0, |row| row.wage)
}

/// Whether `npc` is paid out of its town's treasury: a trade that takes no
/// coin of its own, or somebody with no trade at all.
pub fn town_pays(npc: NpcId) -> bool {
    rows()
        .iter()
        .find(|row| row.npc == npc)
        .is_some_and(|row| row.town_pays || row.works_at.is_none())
}

/// What a trade goes out to take from the land, by its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Gathers {
    /// Fells the trees nearest its work: a woodcutter.
    Fells,
    /// Mines the stones nearest its work: a miner.
    Mines,
    /// Fishes the water nearest its work: a fisher.
    Fishes,
}

/// The ProfessionDB action a cast into the water is, whoever casts.
pub const CATCH: &str = "catch-salmon";

impl Gathers {
    /// What it brings in that a market sells on: the fisher's catch. A
    /// felling's logs and a mine's ore are a workshop's, not a stall's.
    pub fn sold_on(self) -> Option<crate::items::ItemKey> {
        match self {
            Gathers::Fishes => crate::yields::sure(CATCH).map(|(key, _)| key),
            Gathers::Fells | Gathers::Mines => None,
        }
    }
}

/// What `npc`'s row goes out to take from the land, if anything.
pub fn gathers(npc: NpcId) -> Option<Gathers> {
    rows()
        .iter()
        .find(|row| row.npc == npc)
        .and_then(|row| row.gathers)
}

/// Whether any trade makes or grows `item`: what a stall is brought rather
/// than lays out of nowhere.
pub fn made_by_a_trade(item: crate::items::ItemKey) -> bool {
    rows().iter().any(|row| {
        (row.makes_a_day > 0.0 && row.makes.contains(&item))
            || row.gathers.and_then(Gathers::sold_on) == Some(item)
            || row
                .grows
                .iter()
                .any(|plant| crate::crop::of(*plant).is_some_and(|crop| crop.yields == item))
    })
}

/// Whether any keeper's row lays `item` out on a stall, which is a way for a
/// player to come by it with no trade of their own.
pub fn sold_at_a_stall(item: crate::items::ItemKey) -> bool {
    rows().iter().any(|row| row.sells.contains(&item))
}

/// Whether `npc`'s row sells anything at a stall.
pub fn sells(npc: NpcId) -> bool {
    rows()
        .iter()
        .any(|row| row.npc == npc && !row.sells.is_empty())
}

/// What the stall laid as `prop` sells and how fast it restocks, by its
/// keeper's row: nothing at a pitch nobody keeps.
pub fn wares(prop: &crate::settlement::Prop) -> Option<(&'static [crate::items::ItemKey], f64)> {
    kept_by(rows(), prop)
        .filter(|row| !row.sells.is_empty())
        .map(|row| (row.sells.as_slice(), row.restocks))
}

/// One pitch in this many stands empty.
const LET_OF: u64 = 3;

fn is_piece(piece: &str, written: &str) -> bool {
    fn stem(name: &str) -> &str {
        ["_x", "_y", "_e", "_s", "_w", "_n"]
            .iter()
            .find_map(|end| name.strip_suffix(end))
            .unwrap_or(name)
    }
    piece == written || stem(piece) == stem(written)
}

/// Where a household gathers in `house`: by its table or hearth, or inside
/// the door, for a house with neither.
pub fn hearthside(house: &House) -> Spot {
    at_piece(house, false, |piece| {
        is_piece(piece, "table") || is_piece(piece, "hearth")
    })
    .unwrap_or_else(|| spot(house, house.plan.door(), 0))
}

/// The tiles of a settlement's first paved square that nothing stands on.
pub(crate) fn square_of(settlement: &SettlementRow) -> Vec<IVec2> {
    square_in(settlement, Town::Row(settlement.id))
}

/// [`square_of`] for `settlement` laid out as `town`: a generated place's
/// row is laid out as its region.
pub(crate) fn square_in(settlement: &SettlementRow, town: Town) -> Vec<IVec2> {
    let grounds = estate::current().grounds_in(settlement, town);
    let Some(square) = grounds.iter().find(|ground| ground.kind == Lay::Paving) else {
        return Vec::new();
    };
    square
        .tiles()
        .filter(|tile| {
            !settlement
                .props
                .iter()
                .any(|prop| prop.at.floor().as_ivec2() == *tile)
        })
        .collect()
}

/// What a row's `works-at-` tag names a bridge's keeper by.
const BRIDGE: &str = "bridge";

/// Where the `rank`th keeper of `span` at one end stands, in tiles: a tile off
/// its low end, or its high end, at the way's edge rather than in the way, and
/// each after the first two tiles further along the bank.
fn off_the_end(span: crate::bridge::Span, high: bool, rank: u16) -> Vec2 {
    let (low_end, high_end) = span.ends();
    let along = (high_end - low_end).normalize_or_zero();
    let aside = along.perp() * (f32::from(span.width) / 2.0 - 0.5 + 2.0 * f32::from(rank));
    match high {
        false => low_end - along + aside,
        true => high_end + along - aside,
    }
}

/// Peoples every `docs/mapdb` settlement from its standing houses, by
/// [`people_of`].
fn settle(rows: &'static [Row]) -> Vec<Villager> {
    let houses: Vec<crate::settlement::Standing> = standing().collect();
    let mut settlements: Vec<&'static SettlementRow> = Vec::new();
    for house in &houses {
        if !settlements
            .iter()
            .any(|seen| std::ptr::eq(*seen, house.settlement))
        {
            settlements.push(house.settlement);
        }
    }
    let mut people = Vec::new();
    for settlement in settlements {
        let here: Vec<Housed> = houses
            .iter()
            .filter(|house| std::ptr::eq(house.settlement, settlement))
            .map(|house| Housed {
                house: House {
                    id: house.house,
                    corner: house.lot.corner,
                    plan: house.plan,
                },
                building: house.building.id,
                services: &house.building.services,
            })
            .collect();
        people.extend(people_of(
            rows,
            settlement.id,
            square_of(settlement).into(),
            &here,
            &settlement.props,
            &crate::bridge::row_bridges(settlement),
        ));
    }
    for (nth, villager) in people.iter_mut().enumerate() {
        villager.nth = nth as u16;
    }
    introduce(&mut people);
    people
}

/// Everybody given the rest of their place as neighbours, once they are
/// numbered.
fn introduce(people: &mut [Villager]) {
    let mut places: Vec<(RowId, Vec<Neighbour>)> = Vec::new();
    for villager in people.iter() {
        let neighbour = Neighbour {
            nth: villager.nth,
            day: villager.day,
            rota: villager.rota,
        };
        match places
            .iter_mut()
            .find(|(place, _)| *place == villager.settlement)
        {
            Some((_, folk)) => folk.push(neighbour),
            None => places.push((villager.settlement, vec![neighbour])),
        }
    }
    let places: Vec<(RowId, Arc<[Neighbour]>)> = places
        .into_iter()
        .map(|(place, folk)| (place, folk.into()))
        .collect();
    for villager in people.iter_mut() {
        if let Some((_, folk)) = places
            .iter()
            .find(|(place, _)| *place == villager.settlement)
        {
            villager.neighbours = folk.clone();
        }
    }
}

/// Everybody living in a place [`crate::settle_gen`] laid out, by the rule a
/// `docs/mapdb` settlement is peopled by: a function of its region, so the
/// same people every time it is laid out, on every end that asks. Numbered
/// off the region rather than in the world's order, which a generated place
/// has no place in. Made once for each laying of a place: a look over a
/// city asked it for every house, and made the whole city's people each time.
pub fn residents_of(place: &crate::generated::Place) -> Arc<[Villager]> {
    place.people()
}

pub(crate) fn people_here(place: &crate::generated::Place) -> Vec<Villager> {
    let here: Vec<Housed> = place
        .houses
        .iter()
        .map(|raised| Housed {
            house: raised.house,
            building: raised.building.id,
            services: &raised.building.services,
        })
        .collect();
    let square = square_in(&place.row, Town::Region(place.region)).into();
    let bridges = crate::bridge::row_bridges(&place.row);
    let mut people = people_of(
        rows(),
        place.row.id,
        square,
        &here,
        &place.row.props,
        &bridges,
    );
    let first = hash(place.region) as u16;
    for (at, villager) in people.iter_mut().enumerate() {
        villager.nth = first.wrapping_add(at as u16);
    }
    commute(&mut people, place);
    introduce(&mut people);
    people
}

/// The share of `place`'s households who work in the capital put to it:
/// those with no trade of their own, picked by their number.
fn commute(people: &mut [Villager], place: &crate::generated::Place) {
    let share = crate::commute::share(place.site.centre, place.site.tier);
    let Some(row) = rows().iter().find(|row| row.commutes) else {
        return;
    };
    for villager in people.iter_mut() {
        if villager.station.is_some()
            || villager.works_in.is_some()
            || !crate::commute::commutes(place.region, villager.nth, share)
        {
            continue;
        }
        let Some(work) = crate::commute::workplace(place.region, villager.nth) else {
            return;
        };
        villager.npc = row.npc;
        villager.day = &row.day;
        villager.rota = row.rota;
        villager.speed = row.speed;
        villager.greet = &row.greet;
        villager.asleep = &row.asleep;
        villager.commute = Some(work);
    }
}

/// A house and what its building offers.
#[derive(Clone, Copy)]
struct Housed {
    house: House,
    building: RowId,
    services: &'static [crate::settlement::Service],
}

/// Where errands from `home` go among `here`: for each service a building
/// offers, the nearest one offering it.
fn errands_from(home: Spot, here: &[Housed]) -> Vec<(Offer, Spot)> {
    let mut errands: Vec<(Offer, Spot, f32)> = Vec::new();
    for housed in here {
        let door = hearthside(&housed.house);
        let away = door.at.distance_squared(home.at);
        for service in housed.services {
            match errands.iter_mut().find(|(had, ..)| *had == service.kind) {
                Some(errand) if away < errand.2 => *errand = (service.kind, door, away),
                Some(_) => {}
                None => errands.push((service.kind, door, away)),
            }
        }
    }
    errands
        .into_iter()
        .map(|(offer, spot, _)| (offer, spot))
        .collect()
}

/// One settlement's people from its houses `here`, in lot order.
///
/// A house is staffed by every trade row naming its building whose piece it
/// has, or else by the first other trade whose piece it has, and they sleep
/// there if it has a bed. A house with a bed and no trade gets a resident;
/// the beds left go, in lot order, first to the tradesmen whose work has
/// none and then to residents, until every bed has somebody in it.
fn people_of(
    rows: &'static [Row],
    settlement: RowId,
    square: Arc<[IVec2]>,
    housed: &[Housed],
    props: &[crate::settlement::Prop],
    bridges: &[(u16, crate::bridge::Span)],
) -> Vec<Villager> {
    // A house for sale keeps its trade, its worker lodged elsewhere, and
    // nobody sleeps in it.
    let here: Vec<House> = housed
        .iter()
        .map(|housed| housed.house)
        .filter(|house| !house.for_sale())
        .collect();
    let here = here.as_slice();
    let rows_here = || {
        rows.iter()
            .filter(move |row| row.settles.is_none_or(|home| home == settlement))
    };
    let trades: Vec<&Row> = rows_here()
        .filter(|row| row.works_at.as_deref().is_some_and(|piece| piece != BRIDGE))
        .collect();
    let residents: Vec<&Row> = rows_here()
        .filter(|row| row.works_at.is_none() && !row.commutes)
        .collect();
    let mut keepers: Vec<&Row> = rows_here()
        .filter(|row| row.works_at.as_deref() == Some(BRIDGE))
        .collect();
    keepers.sort_by_key(|row| row.along);
    let stalls: Arc<[crate::settlement::Prop]> = props
        .iter()
        .filter(|prop| {
            pitched(prop)
                && let_out(prop)
                && trades.iter().any(|row| {
                    row.works_at
                        .as_deref()
                        .is_some_and(|piece| is_piece(&prop.piece, piece))
                })
        })
        .cloned()
        .collect();
    let mut people = Vec::new();
    // Each house's tradesman, if any, and the beds nobody has yet.
    let mut spare: Vec<(u16, Vec<Spot>)> = Vec::new();
    let mut unhoused: Vec<usize> = Vec::new();

    let mut lot = 0;
    for Housed {
        house, building, ..
    } in housed
    {
        let sale = house.for_sale();
        let mut free = match sale {
            true => Vec::new(),
            false => beds(house),
        };
        let station = |row: &&'static Row| {
            let piece = row.works_at.as_deref()?;
            at_piece(house, false, |had| is_piece(had, piece)).map(|station| (*row, station))
        };
        let mut staff: Vec<(&'static Row, Spot)> = trades
            .iter()
            .filter(|row| row.buildings.contains(building))
            .filter_map(station)
            .collect();
        if staff.is_empty() {
            staff.extend(
                trades
                    .iter()
                    .filter(|row| row.buildings.is_empty())
                    .find_map(station),
            );
        }
        // An infirmary keeps its own, beside whatever the house's trade is:
        // one who heals by hand, at a piece in it.
        let tending = trades.iter().find_map(|row| {
            let piece = row.works_at.as_deref()?;
            if !row.npc.heals().contains(crate::heal::Heals::BY_HAND) {
                return None;
            }
            at_piece(house, true, |had| is_piece(had, piece)).map(|station| (*row, station))
        });
        let mut put = |row: &'static Row, station: Option<Spot>, bed: Option<Spot>| {
            let home = hearthside(house);
            people.push(Villager {
                nth: 0,
                npc: row.npc,
                settlement,
                name: row.name.as_str(),
                works_in: station.map(|_| house.id),
                lives_in: house.id,
                station,
                home,
                bed: bed.unwrap_or(station.unwrap_or(home)),
                speed: row.speed,
                square: square.clone(),
                errands: Vec::new(),
                day: &row.day,
                rota: row.rota,
                greet: &row.greet,
                asleep: &row.asleep,
                neighbours: Arc::from([]),
                stalls: stalls.clone(),
                commute: None,
                homely: Arc::from([]),
            });
            people.len() - 1
        };
        if let Some((row, station)) = tending.filter(|_| !sale) {
            let bed = (!free.is_empty()).then(|| free.remove(0));
            let at = put(row, Some(station), bed);
            if bed.is_none() {
                unhoused.push(at);
            }
        }
        for &(row, station) in &staff {
            let bed = (!free.is_empty()).then(|| free.remove(0));
            let at = put(row, Some(station), bed);
            if bed.is_none() {
                unhoused.push(at);
            }
        }
        if staff.is_empty() && !sale && !free.is_empty() && !residents.is_empty() {
            let row = residents[lot % residents.len()];
            let bed = free.remove(0);
            put(row, None, Some(bed));
        }
        if !sale {
            spare.push((house.id, free));
            lot += 1;
        }
    }

    // A trade worked at a piece out on the open ground -- a market stall --
    // keeps each pitch that is let, stood at its front and lodged wherever a
    // bed is spare. A pitch nobody keeps stands closed.
    let tile = TILE_SIZE as f32;
    for prop in props {
        let Some(row) = kept_by(rows, prop) else {
            continue;
        };
        let station = Spot {
            at: (prop.at + front_of(&prop.piece) * KEEPS_OUT) * tile,
            storey: Storey::GROUND,
        };
        people.push(Villager {
            nth: 0,
            npc: row.npc,
            settlement,
            name: row.name.as_str(),
            works_in: None,
            lives_in: here.first().map_or(0, |house| house.id),
            station: Some(station),
            home: station,
            bed: station,
            speed: row.speed,
            square: square.clone(),
            errands: Vec::new(),
            day: &row.day,
            rota: row.rota,
            greet: &row.greet,
            asleep: &row.asleep,
            neighbours: Arc::from([]),
            stalls: stalls.clone(),
            commute: None,
            homely: Arc::from([]),
        });
        unhoused.push(people.len() - 1);
    }

    // A bridge's keepers stand at the town's first bridge, off the end their
    // row names, in a line along its bank.
    if let Some((_, span)) = bridges.first() {
        let mut ranks = [0u16; 2];
        for row in &keepers {
            let rank = &mut ranks[usize::from(row.far_bank)];
            let station = Spot {
                at: off_the_end(*span, row.far_bank, *rank) * tile,
                storey: Storey::GROUND,
            };
            *rank += 1;
            people.push(Villager {
                nth: 0,
                npc: row.npc,
                settlement,
                name: row.name.as_str(),
                works_in: None,
                lives_in: here.first().map_or(0, |house| house.id),
                station: Some(station),
                home: station,
                bed: station,
                speed: row.speed,
                square: square.clone(),
                errands: Vec::new(),
                day: &row.day,
                rota: row.rota,
                greet: &row.greet,
                asleep: &row.asleep,
                neighbours: Arc::from([]),
                stalls: stalls.clone(),
                commute: None,
                homely: Arc::from([]),
            });
            unhoused.push(people.len() - 1);
        }
    }

    let mut waiting: std::collections::HashSet<usize> = unhoused.iter().copied().collect();
    for at in unhoused {
        waiting.remove(&at);
        let household = rows
            .iter()
            .find(|row| row.npc == people[at].npc)
            .map_or(&[][..], |row| row.household.as_slice());
        let kins = |house: u16| {
            people.iter().enumerate().any(|(nth, kin)| {
                !waiting.contains(&nth) && kin.lives_in == house && household.contains(&kin.npc)
            })
        };
        let following = waiting
            .iter()
            .filter(|nth| household.contains(&people[**nth].npc))
            .count();
        let lodged = spare
            .iter()
            .position(|(house, free)| !free.is_empty() && kins(*house))
            .or_else(|| spare.iter().position(|(_, free)| free.len() > following))
            .or_else(|| spare.iter().position(|(_, free)| !free.is_empty()));
        let Some((house, bed)) = lodged.map(|nth| (spare[nth].0, spare[nth].1.remove(0))) else {
            break;
        };
        let lodging = here
            .iter()
            .find(|standing| standing.id == house)
            .expect("a spare bed is in a house of this settlement");
        let villager = &mut people[at];
        villager.lives_in = house;
        villager.bed = bed;
        villager.home = hearthside(lodging);
    }

    // Every bed left has a sleeper: a house's household is as big as its
    // beds. Each spends the hours at home by their own bed rather than all
    // at one hearth.
    if !residents.is_empty() {
        for (house, free) in spare {
            for bed in free {
                let row = residents[people.len() % residents.len()];
                people.push(Villager {
                    nth: 0,
                    npc: row.npc,
                    settlement,
                    name: row.name.as_str(),
                    works_in: None,
                    lives_in: house,
                    station: None,
                    home: bed,
                    bed,
                    speed: row.speed,
                    square: square.clone(),
                    errands: Vec::new(),
                    day: &row.day,
                    rota: row.rota,
                    greet: &row.greet,
                    asleep: &row.asleep,
                    neighbours: Arc::from([]),
                    stalls: stalls.clone(),
                    commute: None,
                    homely: Arc::from([]),
                });
            }
        }
    }
    for villager in &mut people {
        villager.errands = errands_from(villager.home, housed);
    }
    name(&mut people, rows, settlement);
    people
}

/// Everybody of a settlement called by their name and their trade: a named
/// row by its own, the rest by a name drawn off where they sleep, so it stays
/// theirs whatever else the world builds, and no two of a place share one.
/// Those who sleep under one roof share its family name; a lodger, who works
/// elsewhere, keeps their own.
fn name(people: &mut [Villager], rows: &[Row], settlement: RowId) {
    let place = IVec2::new(settlement.0 as i32, (settlement.0 >> 32) as i32);
    let lodger = |villager: &Villager| {
        villager.station.is_some() && villager.works_in != Some(villager.lives_in)
    };
    let mut roofs: std::collections::HashMap<u16, IVec2> = Default::default();
    for villager in people.iter().filter(|villager| !lodger(villager)) {
        let bed = villager.bed.at.round().as_ivec2();
        roofs
            .entry(villager.lives_in)
            .and_modify(|first| *first = (*first).min(bed))
            .or_insert(bed);
    }
    let mut taken = std::collections::HashSet::new();
    for villager in people.iter_mut() {
        let Some(row) = rows.iter().find(|row| row.npc == villager.npc) else {
            continue;
        };
        let title = row.title.as_deref();
        if row.person {
            villager.name = crate::names::called(&row.name, title);
            continue;
        }
        let bed = villager.bed.at.round().as_ivec2();
        let mut seed = hash(bed ^ place) ^ hash(IVec2::new(row.npc.0 as i32, 4337));
        let household = (!lodger(villager))
            .then(|| roofs.get(&villager.lives_in))
            .flatten()
            .map(|roof| crate::names::family(hash(*roof ^ place)));
        let roofed = household.and_then(|family| {
            (0..crate::names::GIVEN.len() as u32).find_map(|nth| {
                let given = crate::names::drawn(seed.wrapping_add(nth)).0;
                taken.insert((given, family)).then_some((given, family))
            })
        });
        let (given, family) = match roofed {
            Some(name) => name,
            None => loop {
                let drawn = crate::names::drawn(seed);
                if taken.insert(drawn)
                    || taken.len() >= crate::names::GIVEN.len() * crate::names::FAMILY.len()
                {
                    break drawn;
                }
                seed = seed.wrapping_add(1);
            },
        };
        villager.name = crate::names::called(&format!("{given} {family}"), title);
    }
    for at in 0..people.len() {
        let Some(row) = rows.iter().find(|row| row.npc == people[at].npc) else {
            continue;
        };
        if row.person || row.homely.is_empty() || lodger(&people[at]) {
            continue;
        }
        let housemate = (1..people.len())
            .map(|step| &people[(at + step) % people.len()])
            .find(|other| {
                other.lives_in == people[at].lives_in
                    && !lodger(other)
                    && !rows.iter().any(|row| row.npc == other.npc && row.person)
            });
        let Some(given) = housemate.and_then(|other| other.name.split(' ').next()) else {
            continue;
        };
        let slug = row.npc.slug();
        people[at].homely = (0..row.homely.len())
            .map(|nth| Line::row(slug, "kin", nth).with("kin", given))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_crossings_keepers_stand_off_either_end_of_rarefords_river_bridge_alone() {
        let rareford = RowId::of("rareford");
        let (_, span) = *crate::settlement::settlements()
            .iter()
            .find(|row| row.id == rareford)
            .map(crate::bridge::row_bridges)
            .expect("Rareford is a baked settlement")
            .first()
            .expect("Rareford has a bridge");
        let (low, high) = span.ends();
        for (slug, end) in [("marlow-fordham", low), ("wren-reedley", high)] {
            let keepers: Vec<Villager> = villagers()
                .iter()
                .filter(|villager| villager.npc == NpcId::of(slug))
                .cloned()
                .collect();
            assert_eq!(keepers.len(), 1, "{slug} is one somebody, not a trade");
            let keeper = &keepers[0];
            assert_eq!(keeper.settlement, rareford);
            let at = keeper.station.expect("a keeper has a station").at / TILE_SIZE as f32;
            let reach = f32::from(span.width) / 2.0 + 1.5;
            assert!(at.distance(end) < reach, "{slug} at {at}, the end at {end}");
            assert!(!span.holds_point(at), "{slug} stands off the deck");
            assert_ne!(Some(keeper.bed), keeper.station, "{slug} sleeps in a bed");
        }
        let roof = |slug: &str| {
            villagers()
                .iter()
                .find(|villager| villager.npc == NpcId::of(slug))
                .map(|villager| villager.lives_in)
        };
        assert_eq!(
            roof("marlow-fordham"),
            roof("wren-reedley"),
            "man and wife share a roof"
        );
    }

    #[test]
    fn the_crossings_other_people_stand_along_its_banks_beside_its_keepers() {
        let rareford = RowId::of("rareford");
        let (_, span) = *crate::settlement::settlements()
            .iter()
            .find(|row| row.id == rareford)
            .map(crate::bridge::row_bridges)
            .expect("Rareford is a baked settlement")
            .first()
            .expect("Rareford has a bridge");
        let (low, high) = span.ends();
        let station = |slug: &str| {
            let found: Vec<Villager> = villagers()
                .iter()
                .filter(|villager| villager.npc == NpcId::of(slug))
                .cloned()
                .collect();
            assert_eq!(found.len(), 1, "{slug} is one somebody, not a trade");
            assert_eq!(found[0].settlement, rareford, "{slug} lives in Rareford");
            assert_ne!(
                Some(found[0].bed),
                found[0].station,
                "{slug} sleeps in a bed"
            );
            found[0].station.expect("a keeper has a station").at / TILE_SIZE as f32
        };
        let mut stood: Vec<Vec2> = Vec::new();
        for (slug, end, keeper) in [
            ("tam-holloway", low, "marlow-fordham"),
            ("maren-ashwell", low, "marlow-fordham"),
            ("ambrose-coldridge", high, "wren-reedley"),
        ] {
            let at = station(slug);
            assert!(!span.holds_point(at), "{slug} stands off the deck");
            assert!(
                crate::height::walkable(at.floor().as_ivec2()),
                "{slug} stands on ground at {at}"
            );
            assert!(
                at.distance(end) > station(keeper).distance(end),
                "{slug} stands further along the bank than {keeper}"
            );
            assert!(
                at.distance(end) < f32::from(span.width) + 6.0,
                "{slug} at {at}, the end at {end}"
            );
            assert!(
                stood.iter().all(|other| other.distance(at) > 1.0),
                "{slug} stands on somebody"
            );
            stood.push(at);
        }
    }

    #[test]
    fn everybody_has_a_name_of_their_own_and_is_called_by_their_trade() {
        let all = villagers();
        let marlow = all
            .iter()
            .find(|v| v.npc == NpcId::of("marlow-fordham"))
            .unwrap();
        assert_eq!(marlow.name, "Marlow Fordham, the Bridge Keeper");
        let baker = all.iter().find(|v| v.npc == NpcId::of("baker")).unwrap();
        let (full, title) = baker.name.split_once(", the ").expect("a trade is named");
        assert_eq!(title, "Baker");
        assert_eq!(full.split(' ').count(), 2, "{full}");
        let resident = all.iter().find(|v| v.npc == NpcId::of("villager")).unwrap();
        assert!(!resident.name.contains(", the "), "{}", resident.name);
        let mut places: std::collections::HashMap<RowId, std::collections::HashSet<&str>> =
            Default::default();
        for villager in all.iter() {
            let full = villager.name.split(", the ").next().unwrap();
            assert!(
                places.entry(villager.settlement).or_default().insert(full),
                "two of one place called {full}"
            );
        }
        let mut roofs: std::collections::HashMap<(RowId, u16), std::collections::HashSet<&str>> =
            Default::default();
        for villager in all.iter().filter(|villager| {
            !rows()
                .iter()
                .any(|row| row.npc == villager.npc && row.person)
                && (villager.station.is_none() || villager.works_in == Some(villager.lives_in))
        }) {
            let full = villager.name.split(", the ").next().unwrap();
            let family = full.split_once(' ').expect("a given and a family name").1;
            roofs
                .entry((villager.settlement, villager.lives_in))
                .or_default()
                .insert(family);
        }
        for ((_, house), families) in &roofs {
            assert_eq!(families.len(), 1, "house {house} has {families:?}");
        }
    }

    #[test]
    fn villagers_and_airship_hands_answer_and_squads_do_not() {
        assert!(answers(rows()[0].npc));
        assert!(answers(NpcId::of("goblin-engineer")), "an airship hand");
        assert!(!answers(NpcId::of("goblin-scout")));
        assert!(!answers(NpcId::of("goblin-mage")));
    }

    /// A trade makes nothing its own level would be refused at a station:
    /// the row asks of a villager what it asks of a player.
    #[test]
    fn a_trade_reaches_everything_it_makes() {
        use kbve_proto::kbve::profession::v1::ProfessionRegistry;
        use prost::Message;
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        for row in rows().iter().filter(|row| row.makes_a_day > 0.0) {
            for item in &row.makes {
                let item = crate::items::get(*item).r#ref.as_str();
                let easiest = registry
                    .professions
                    .iter()
                    .flat_map(|trade| trade.actions.iter().map(move |action| (trade, action)))
                    .filter(|(_, action)| {
                        action
                            .outputs
                            .iter()
                            .any(|output| output.item_ref == item && output.chance.is_none())
                    })
                    .min_by_key(|(_, action)| action.required_level);
                if let Some((trade, action)) = easiest {
                    assert!(
                        trade.trade_level.unwrap_or(0) >= action.required_level,
                        "{} makes {item}, and {} asks {} of {}",
                        row.name,
                        action.r#ref,
                        action.required_level,
                        trade.r#ref,
                    );
                }
            }
        }
    }

    /// Every trade names the level its hands work at, even one no hand works
    /// yet: a trade without one is worked at nought, and nothing says so.
    #[test]
    fn every_trade_names_the_level_its_hands_work_at() {
        use kbve_proto::kbve::profession::v1::ProfessionRegistry;
        use prost::Message;
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        let unnamed: Vec<&str> = registry
            .professions
            .iter()
            .filter(|trade| trade.trade_level.is_none())
            .map(|trade| trade.r#ref.as_str())
            .collect();
        assert!(unnamed.is_empty(), "{unnamed:?} name no trade_level");
    }

    /// A trade's unlock names an action of its own that is played, not a
    /// draft: an unlock of nothing is a promise the game does not keep.
    #[test]
    fn every_unlock_is_an_action_of_its_trade() {
        use kbve_proto::kbve::profession::v1::ProfessionRegistry;
        use prost::Message;
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        for trade in &registry.professions {
            for unlock in &trade.unlocks {
                let Some(action) = unlock.action_ref.as_deref() else {
                    continue;
                };
                assert!(
                    trade.actions.iter().any(|played| played.r#ref == action),
                    "{} unlocks {action}, which it does not play",
                    trade.r#ref,
                );
            }
        }
    }

    /// Gathering is paced by blows, or done at a stroke, so a node's row has
    /// no time for a level to hasten: a haste there would be read by nothing.
    #[test]
    fn no_gathering_names_a_haste() {
        use kbve_proto::kbve::profession::v1::ProfessionRegistry;
        use prost::Message;
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        let hastened: Vec<&str> = registry
            .professions
            .iter()
            .flat_map(|trade| &trade.actions)
            .filter(|action| action.resource_node_ref.is_some())
            .filter(|action| action.haste_per_level.is_some_and(|haste| haste != 0.0))
            .map(|action| action.r#ref.as_str())
            .collect();
        assert!(hastened.is_empty(), "{hastened:?} name a haste");
    }

    #[test]
    fn every_trade_sells_what_it_makes_for_more_than_goes_into_it() {
        for row in rows() {
            for (made, inputs) in row.makes.iter().zip(&row.inputs) {
                let cost: u32 = inputs
                    .iter()
                    .map(|(key, count)| crate::items::price(*key) * u32::from(*count))
                    .sum();
                assert!(
                    cost < crate::items::price(*made),
                    "{} makes {} worth {} from {cost} of goods",
                    row.name,
                    crate::items::get(*made).name,
                    crate::items::price(*made),
                );
            }
        }
    }

    #[test]
    fn the_physician_sends_potions_to_the_stall_from_what_the_forager_brings() {
        use crate::items::item;
        let physician = crate::villagers::recipe(NpcId::of("physician")).expect("a physician");
        assert!(physician.makes.contains(&item::POTION));
        assert!(physician.makes.contains(&item::ANTIDOTE));
        assert!(physician.uses.contains(&item::DAISY));
        assert!(crate::villagers::made_by_a_trade(item::DAISY));
        assert!(rows().iter().any(|row| row.sells.contains(&item::POTION)));
    }

    #[test]
    fn everything_a_trade_makes_goes_somewhere() {
        let wanted = |key: crate::items::ItemKey| {
            rows()
                .iter()
                .any(|row| row.uses.contains(&key) || row.sells.contains(&key))
                || crate::make::is_food(key)
                || crate::items::DRINKS.contains(&key)
                || crate::stock::meals().contains(&key)
        };
        let nowhere: Vec<String> = rows()
            .iter()
            .flat_map(|row| row.makes.iter())
            .filter(|key| !wanted(**key))
            .map(|key| crate::items::get(*key).name.clone())
            .collect();
        assert!(nowhere.is_empty(), "made for nobody: {nowhere:?}");
    }

    #[test]
    fn a_trade_on_its_day_off_is_about_the_square_in_its_working_hours() {
        let smith = villagers()
            .iter()
            .find(|villager| villager.npc == NpcId::of("smith"))
            .cloned()
            .expect("a smith");
        assert!(smith.rota().off > 0, "the smith works every day");
        let (day_off, day_on) = {
            let mut days = (0..64).map(|day| (day, smith.rota().works(smith.nth, day)));
            (
                days.clone().find(|(_, works)| !works).expect("a day off").0,
                days.find(|(_, works)| *works).expect("a day on").0,
            )
        };
        let (hour, _) = smith
            .routine()
            .iter()
            .find(|(_, doing)| *doing == Doing::Work)
            .copied()
            .expect("hours at work");
        let at = |day: i64| WorldTime::from_days(day as f64 + (f64::from(hour) + 1.0) / 24.0);
        assert_eq!(smith.doing(at(day_on)), Doing::Work);
        assert_eq!(smith.doing(at(day_off)), Doing::Square);
    }

    #[test]
    fn every_trade_is_paid_a_wage() {
        let unpaid: Vec<&str> = rows()
            .iter()
            .filter(|row| row.works_at.is_some() && row.wage == 0)
            .map(|row| row.name.as_str())
            .collect();
        assert!(unpaid.is_empty(), "work for nothing: {unpaid:?}");
    }

    #[test]
    fn a_herder_raises_its_hides_rather_than_scraping_pelts() {
        let herder = rows()
            .iter()
            .find(|row| row.npc == NpcId::of("herder"))
            .expect("a herder row");
        assert!(
            herder
                .makes
                .contains(&crate::items::key_of("hide").expect("a hide row"))
        );
        assert!(herder.uses.is_empty(), "{:?}", herder.uses);
    }

    use super::*;

    /// On a busy square some stand round in circles of talk: two or more round
    /// one middle, each on its ring, and nobody in a circle of their own.
    #[test]
    fn a_busy_square_gathers_into_circles_of_talk() {
        let all = villagers();
        let mut best = 0;
        let mut shopped = false;
        for hour in 0..24 {
            // A second into the hour, before anybody dealt in has left.
            let now = WorldTime::from_days(
                3.0 + f64::from(hour) / 24.0 + 1.0 / crate::clock::DAY_SECONDS,
            );
            let mut circles: std::collections::HashMap<(RowId, [u32; 2]), usize> =
                std::collections::HashMap::new();
            for villager in all.iter() {
                if let Some(chat) = villager.chat(now) {
                    if chat.shopping {
                        let across = (SHOPS_FROM - KEEPS_OUT) * TILE_SIZE as f32;
                        assert!(
                            (chat.at.distance(chat.middle) - across).abs() < TILE_SIZE as f32,
                            "{} shops {} from the keeper",
                            villager.name,
                            chat.at.distance(chat.middle)
                        );
                        shopped = true;
                        continue;
                    }
                    assert!(
                        chat.at.distance(chat.middle) <= RING + RING_SLACK + 0.01,
                        "{} stands {} from its circle",
                        villager.name,
                        chat.at.distance(chat.middle)
                    );
                    let key = (
                        villager.settlement,
                        [chat.middle.x.to_bits(), chat.middle.y.to_bits()],
                    );
                    *circles.entry(key).or_default() += 1;
                }
            }
            assert!(
                circles.values().all(|members| *members >= FEWEST),
                "somebody stood in a circle alone at hour {hour}: {circles:?}"
            );
            best = best.max(circles.values().copied().max().unwrap_or(0));
        }
        assert!(best >= FEWEST, "nobody ever stood in a circle");
        assert!(shopped, "nobody ever went shopping at an open stall");
    }

    /// Who lives in a village has something to say to the rest of it.
    #[test]
    fn villagers_have_small_talk() {
        for slug in ["villager", "baker", "smith", "merchant"] {
            assert!(
                !small_talk(NpcId::of(slug)).is_empty(),
                "{slug} has nothing to say"
            );
        }
        assert!(small_talk(NpcId::of("poison-slime")).is_empty());
    }

    use crate::structures::inside;

    /// Long Field's villagers of the row `slug`.
    fn by_slug(slug: &str) -> Vec<Villager> {
        villagers()
            .iter()
            .filter(|villager| villager.settlement == RowId::of("long-field-village"))
            .filter(|villager| villager.npc == NpcId::of(slug))
            .cloned()
            .collect()
    }

    fn at_hour(hour: f32) -> WorldTime {
        WorldTime::from_days(3.0 + f64::from(hour) / 24.0)
    }

    /// A market keeps most of its pitches: a stallholder at the front of each
    /// one let, none at the rest, and a pitch is open in its keeper's working
    /// hours and closed at night.
    #[test]
    fn a_let_stall_has_a_keeper_and_opens_by_day() {
        let stalls: Vec<&crate::settlement::Prop> = crate::settlement::settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .filter(|prop| prop.piece.starts_with("stall"))
            .collect();
        let let_ = stalls.iter().filter(|prop| let_out(prop)).count();
        assert!(
            let_ > 0 && let_ < stalls.len(),
            "{let_} of {} let",
            stalls.len()
        );
        // Out on the market, not behind a building's own counter.
        let keepers: Vec<Villager> = villagers()
            .iter()
            .filter(|villager| sells(villager.npc) && villager.works_in.is_none())
            .cloned()
            .collect();
        assert_eq!(keepers.len(), let_);
        let kinds: std::collections::HashSet<_> = stalls
            .iter()
            .filter_map(|prop| wares(prop).map(|(wares, _)| wares.as_ptr()))
            .collect();
        assert!(kinds.len() > 1, "every stall sells the same");
        for prop in &stalls {
            let front = (prop.at + front_of(&prop.piece) * KEEPS_OUT) * TILE_SIZE as f32;
            let kept = keepers
                .iter()
                .any(|keeper| keeper.station.is_some_and(|spot| spot.at == front));
            assert_eq!(kept, let_out(prop), "{} at {}", prop.piece, prop.at);
            assert_eq!(stall_open(prop, at_hour(10.0)), let_out(prop));
            assert_eq!(wares(prop).is_some(), let_out(prop));
            let found = crate::furnished::stall_at(prop.at.floor().as_ivec2());
            assert_eq!(found.map(|found| found.at), Some(prop.at));
            assert!(!stall_open(prop, at_hour(23.0)));
        }
    }

    /// Rareford's wizard tower keeps a chandler behind its arcane counter,
    /// open by day, selling the chapel's linen and the tower's wands.
    #[test]
    fn the_tower_chandler_keeps_the_arcane_counter() {
        let chandler = villagers()
            .iter()
            .find(|villager| villager.npc == NpcId::of("tower-chandler"))
            .cloned()
            .expect("nobody keeps the tower's counter");
        assert!(chandler.works_in.is_some(), "the chandler works nowhere");
        let at = chandler.station.expect("the chandler has no station").at;
        let counter = crate::furnished::open_stall_near(at, at_hour(10.0))
            .expect("no open counter by the chandler");
        assert!(counter.piece.starts_with("stall_arcana"));
        let (wares, _) = wares(&counter).expect("the counter sells nothing");
        let hat = crate::items::key_of("linen-witch-hat").unwrap();
        let wand = crate::items::key_of("ice-shard-wand").unwrap();
        assert!(wares.contains(&hat) && wares.contains(&wand));
        assert!(crate::furnished::open_stall_near(at, at_hour(23.0)).is_none());
    }

    /// The fish market's counter is a counter like a stall's: its keeper
    /// sells the fisher's catch over it while at work.
    #[test]
    fn the_fishmonger_sells_salmon_over_its_counter() {
        let monger = villagers()
            .iter()
            .find(|villager| villager.npc == NpcId::of("fishmonger"))
            .cloned()
            .expect("nobody keeps the fish market");
        let at = monger.station.expect("the fishmonger has no station").at;
        let counter = crate::furnished::open_stall_near(at, at_hour(10.0))
            .expect("no open counter by the fishmonger");
        let (wares, _) = wares(&counter).expect("the counter sells nothing");
        assert!(wares.contains(&crate::items::key_of("salmon").unwrap()));
    }

    /// A resident on an errand goes to the nearest building of their place
    /// that offers what the errand is for, and comes home after.
    #[test]
    fn an_errand_goes_to_the_building_that_offers_it() {
        let place = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .find(|place| place.tier == crate::settle_gen::Tier::City)
            .expect("a generated city near the middle of the world");
        let people = residents_of(&place);
        let shopper = people
            .iter()
            .find(|villager| {
                villager.npc == NpcId::of("villager")
                    && villager
                        .errands
                        .iter()
                        .any(|(offer, _)| *offer == Offer::Merchant)
            })
            .expect("nobody in a city with a market to go to");
        let market = shopper
            .errands
            .iter()
            .find(|(offer, _)| *offer == Offer::Merchant)
            .unwrap()
            .1;
        assert_ne!(market, shopper.home);
        let morning = at_hour(9.75);
        assert_eq!(shopper.doing(morning), Doing::Errand(Offer::Merchant));
        assert_eq!(shopper.goal(morning), market);
        assert_ne!(shopper.goal(at_hour(10.9)), market, "they never came home");
    }

    /// A city's shopkeeper takes the day's money to its bank after closing.
    #[test]
    fn a_shopkeeper_banks_after_closing() {
        let (place, keeper) = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .filter(|place| place.tier == crate::settle_gen::Tier::City)
            .find_map(|place| {
                let keeper = residents_of(&place)
                    .iter()
                    .find(|villager| {
                        villager.npc == NpcId::of("shopkeeper")
                            && villager
                                .errands
                                .iter()
                                .any(|(offer, _)| *offer == Offer::Bank)
                    })?
                    .clone();
                Some((place, keeper))
            })
            .expect("no generated city with a shop and a bank near the middle of the world");
        let bank = keeper
            .errands
            .iter()
            .find(|(offer, _)| *offer == Offer::Bank)
            .unwrap()
            .1;
        let evening = at_hour(19.0);
        assert_eq!(
            keeper.doing(evening),
            Doing::Errand(Offer::Bank),
            "{:?}",
            place.region
        );
        assert_eq!(keeper.goal(evening), bank);
    }

    /// Every bed of a generated place has somebody sleeping in it.
    #[test]
    fn every_bed_of_a_generated_place_has_a_sleeper() {
        let place = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .find(|place| place.tier == crate::settle_gen::Tier::City)
            .expect("a generated city near the middle of the world");
        let people = residents_of(&place);
        let slept_in: Vec<Spot> = people.iter().map(|villager| villager.bed).collect();
        let mut counted = 0;
        for raised in &place.houses {
            for bed in beds(&raised.house) {
                counted += 1;
                assert!(
                    slept_in.contains(&bed),
                    "a bed of house {} is empty",
                    raised.house.id
                );
            }
        }
        assert!(people.len() >= counted);
    }

    /// Every farmhouse of a generated town or city has its farmer.
    #[test]
    fn every_farmhouse_has_its_farmer() {
        let farmer = NpcId::of("farmer");
        let mut farmhouses = 0;
        for place in (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .filter(|place| place.tier as u8 >= crate::settle_gen::Tier::Town as u8)
            .take(6)
        {
            let farms: Vec<u16> = place
                .houses
                .iter()
                .filter(|raised| raised.building.slug == "farmhouse")
                .map(|raised| raised.house.id)
                .collect();
            farmhouses += farms.len();
            let people = residents_of(&place);
            for farm in farms {
                assert!(
                    people
                        .iter()
                        .any(|villager| villager.npc == farmer && villager.works_in == Some(farm)),
                    "farmhouse {farm} of {:?} has no farmer",
                    place.region
                );
            }
        }
        assert!(farmhouses > 0, "no farmhouse in six towns");
    }

    /// Every house with a trade's piece is staffed, not one a place, and a
    /// trade naming a house's building takes it before one that does not.
    #[test]
    fn every_house_with_a_trades_piece_is_staffed() {
        let place = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .find(|place| place.tier == crate::settle_gen::Tier::City)
            .expect("a generated city near the middle of the world");
        let here: Vec<Housed> = place
            .houses
            .iter()
            .map(|raised| Housed {
                house: raised.house,
                building: raised.building.id,
                services: &raised.building.services,
            })
            .collect();
        let with_bed: Vec<&Housed> = here
            .iter()
            .filter(|housed| !beds(&housed.house).is_empty())
            .collect();
        assert!(with_bed.len() > 1, "a city of one bed");
        let named = with_bed[0].building;
        let row = |npc: &str, buildings: Vec<RowId>| Row {
            npc: NpcId::of(npc),
            name: npc.to_string(),
            title: None,
            works_at: Some("bed_head".to_string()),
            far_bank: false,
            along: false,
            buildings,
            person: false,
            settles: None,
            household: Vec::new(),
            sells: Vec::new(),
            noble: false,
            restocks: 0.0,
            makes: Vec::new(),
            makes_a_day: 0.0,
            inputs: Vec::new(),
            uses: Vec::new(),
            uses_nothing: false,
            grows: Vec::new(),
            gathers: None,
            wage: 0,
            town_pays: false,
            commutes: false,
            day: Vec::new(),
            rota: Rota::default(),
            speed: WALK_SPEED,
            greet: Vec::new(),
            asleep: Vec::new(),
            homely: Vec::new(),
        };
        let rows: &'static [Row] = Box::leak(Box::new([
            row("sleeper", Vec::new()),
            row("keeper", vec![named]),
        ]));
        let people = people_of(rows, place.row.id, Arc::from([]), &here, &[], &[]);
        for housed in &with_bed {
            let staff: Vec<NpcId> = people
                .iter()
                .filter(|villager| villager.works_in == Some(housed.house.id))
                .map(|villager| villager.npc)
                .collect();
            let wanted = match housed.building == named {
                true => NpcId::of("keeper"),
                false => NpcId::of("sleeper"),
            };
            assert_eq!(staff, vec![wanted], "house {}", housed.house.id);
        }
    }

    /// A lodger is put up under their family's roof before the first spare
    /// bed in town.
    #[test]
    fn a_lodger_sleeps_under_their_familys_roof_when_a_bed_there_is_spare() {
        let place = (-12..=12)
            .flat_map(|y| (-12..=12).map(move |x| IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .find(|place| place.tier == crate::settle_gen::Tier::City)
            .expect("a generated city near the middle of the world");
        let rareford = crate::settlement::settlements()
            .iter()
            .find(|row| row.id == RowId::of("rareford"))
            .expect("Rareford is a baked settlement");
        let bridges = crate::bridge::row_bridges(rareford);
        let here: Vec<Housed> = place
            .houses
            .iter()
            .map(|raised| Housed {
                house: raised.house,
                building: raised.building.id,
                services: &raised.building.services,
            })
            .collect();
        let first = here
            .iter()
            .find(|housed| !housed.house.for_sale() && !beds(&housed.house).is_empty())
            .expect("a bed in the city");
        let family = here
            .iter()
            .rev()
            .find(|housed| {
                housed.building != first.building
                    && !housed.house.for_sale()
                    && beds(&housed.house).len() > 1
                    && at_piece(&housed.house, false, |had| is_piece(had, "bed_head")).is_some()
            })
            .expect("a house of two beds unlike the first");
        let row = |npc: &str, works_at: &str, buildings: Vec<RowId>, household: Vec<NpcId>| Row {
            npc: NpcId::of(npc),
            name: npc.to_string(),
            title: None,
            works_at: Some(works_at.to_string()),
            far_bank: false,
            along: false,
            buildings,
            person: false,
            settles: None,
            household,
            sells: Vec::new(),
            noble: false,
            restocks: 0.0,
            makes: Vec::new(),
            makes_a_day: 0.0,
            inputs: Vec::new(),
            uses: Vec::new(),
            uses_nothing: false,
            grows: Vec::new(),
            gathers: None,
            wage: 0,
            town_pays: false,
            commutes: false,
            day: Vec::new(),
            rota: Rota::default(),
            speed: WALK_SPEED,
            greet: Vec::new(),
            asleep: Vec::new(),
            homely: Vec::new(),
        };
        let lodger = |household: Vec<NpcId>| {
            let rows: &'static [Row] = Box::leak(Box::new([
                row("tradesman", "bed_head", vec![family.building], Vec::new()),
                row("lodger", BRIDGE, Vec::new(), household),
            ]));
            people_of(rows, place.row.id, Arc::from([]), &here, &[], &bridges)
                .iter()
                .find(|villager| villager.npc == NpcId::of("lodger"))
                .expect("the lodger is peopled")
                .lives_in
        };
        assert_eq!(
            lodger(Vec::new()),
            first.house.id,
            "a stranger takes the first bed"
        );
        let roofs: Vec<u16> = here
            .iter()
            .filter(|housed| housed.building == family.building)
            .map(|housed| housed.house.id)
            .collect();
        let kin = lodger(vec![NpcId::of("tradesman")]);
        assert!(
            roofs.contains(&kin),
            "kin lodged in {kin}, not one of {roofs:?}"
        );
    }

    /// Every stop of every villager row is one this rule knows what to do
    /// with: a task it cannot read would be hours the row meant for something
    /// spent at whatever came before.
    #[test]
    fn every_stop_of_a_villager_row_is_read() {
        let registry = NpcRegistry::decode(kbve_registry::NPCDB).unwrap();
        let mut seen = 0;
        for npc in registry
            .npcs
            .iter()
            .filter(|npc| crate::sheet::ours(npc) && npc.tags.iter().any(|tag| tag == "villager"))
        {
            let stops = &npc.routine.as_ref().expect("a villager has a day").stops;
            assert!(!stops.is_empty(), "{} has no day", npc.r#ref);
            for stop in stops {
                let task = stop.task.as_deref().unwrap_or_default();
                assert!(
                    Doing::of(task).is_some(),
                    "{}: no rule for '{task}'",
                    npc.r#ref
                );
            }
            seen += 1;
        }
        assert!(seen >= 2, "no villager rows");
    }

    /// Long Field has an inn, a bakery, a smithy, a store and a chapel, and
    /// somebody works each; its houses have somebody living in them.
    #[test]
    fn long_field_is_peopled_by_its_buildings() {
        for trade in ["innkeeper", "baker", "smith", "shopkeeper", "priest"] {
            let working = by_slug(trade);
            assert_eq!(working.len(), 1, "{trade}s: {}", working.len());
            assert!(
                working[0].station.is_some(),
                "a {trade} with nowhere to work"
            );
        }
        assert!(
            by_slug("villager").len() >= 3,
            "too few living in Long Field"
        );
    }

    /// Everybody's stations, homes and beds are inside a house, on a tile with
    /// nothing standing on it: but for a stallholder's station, out on the
    /// square at the front of the stall, and a bridge keeper's at its end.
    #[test]
    fn everybody_stands_indoors_where_they_work_and_sleep() {
        for villager in villagers().iter() {
            let keeps_bridge = rows()
                .iter()
                .any(|row| row.npc == villager.npc && row.works_at.as_deref() == Some(BRIDGE));
            let indoors = !sells(villager.npc) && !keeps_bridge;
            let spots = villager
                .station
                .iter()
                .filter(|_| indoors)
                .chain([&villager.home, &villager.bed]);
            for spot in spots {
                assert!(
                    inside(spot.at).is_some(),
                    "{} #{} put outdoors at {}",
                    villager.name,
                    villager.nth,
                    spot.at
                );
            }
        }
    }

    /// A tradesman whose work has no bed sleeps in somebody's spare one rather
    /// than at the anvil.
    #[test]
    fn a_smith_sleeps_in_a_bed_elsewhere() {
        let smith = by_slug("smith").remove(0);
        assert_ne!(
            Some(smith.lives_in),
            smith.works_in,
            "the smith sleeps at the forge"
        );
        assert_ne!(Some(smith.bed), smith.station);
    }

    /// By day the trades are at work, at night everybody is in bed, and the
    /// square has somebody on it some of the day.
    #[test]
    fn a_day_goes_work_square_and_bed() {
        let baker = by_slug("baker").remove(0);
        assert_eq!(baker.doing(at_hour(8.0)), Doing::Work);
        assert_eq!(baker.goal(at_hour(8.0)), baker.station.unwrap());
        assert_eq!(
            baker.doing(at_hour(2.0)),
            Doing::Sleep,
            "before the first stop"
        );
        for villager in villagers().iter() {
            assert_eq!(
                villager.goal(at_hour(0.0)),
                villager.bed,
                "{} up at midnight",
                villager.name
            );
        }
        let out = (0..96)
            .map(|quarter| at_hour(quarter as f32 / 4.0))
            .filter(|now| {
                villagers()
                    .iter()
                    .any(|villager| villager.doing(*now) == Doing::Square)
            })
            .count();
        assert!(out > 8, "the square is empty all day");
    }

    /// Two on the square do not stand on one tile, and one does not stand on
    /// the same tile all morning.
    #[test]
    fn the_square_is_walked_about() {
        let living = by_slug("villager");
        let one = &living[0];
        let spots: Vec<Vec2> = (0..8)
            // Over hours: a circle of talk holds its people for one.
            .map(|step| one.goal(at_hour(7.5 + step as f32 / 4.0)).at)
            .collect();
        assert!(
            spots.windows(2).any(|pair| pair[0] != pair[1]),
            "stood still all morning"
        );
        let first = living[0].about_the_square(at_hour(8.0)).unwrap();
        let second = living[1].about_the_square(at_hour(8.0)).unwrap();
        assert_ne!(first, second, "two people in one spot");
    }

    /// A trade is worked at its piece however the house it is in is turned.
    #[test]
    fn a_turned_piece_is_still_the_piece_its_row_names() {
        assert!(is_piece("counter_y", "counter_x"));
        assert!(is_piece("oven_e", "oven"));
        assert!(is_piece("anvil", "anvil"));
        assert!(!is_piece("oven_w", "hearth"));
        assert!(!is_piece("bar_x", "barrel"));
    }

    /// Each walks at their row's pace, a metre a tile, and somebody whose row
    /// gives none at the adventurer's.
    #[test]
    fn a_villager_walks_at_their_rows_pace() {
        let registry = NpcRegistry::decode(kbve_registry::NPCDB).unwrap();
        for villager in villagers().iter() {
            let row = registry
                .npcs
                .iter()
                .find(|npc| NpcId::of(&npc.r#ref) == villager.npc)
                .unwrap();
            let pace = row.routine.as_ref().and_then(|routine| routine.walk_speed);
            assert_eq!(
                villager.speed,
                pace.map_or(WALK_SPEED, |metres| metres * TILE_SIZE as f32),
                "{}",
                villager.name
            );
        }
        let baker = by_slug("baker").remove(0);
        assert!(
            baker.speed > 0.0 && baker.speed < WALK_SPEED,
            "{}",
            baker.speed
        );
    }

    /// A household speaks of its own: a `kin` line names somebody under the
    /// same roof, never a lodger or a stranger.
    #[test]
    fn a_villager_speaks_of_somebody_they_live_with() {
        let all = villagers();
        let mut homely = 0;
        for villager in all.iter().filter(|villager| !villager.homely.is_empty()) {
            homely += 1;
            let housemates: Vec<&str> = all
                .iter()
                .filter(|other| {
                    other.settlement == villager.settlement
                        && other.lives_in == villager.lives_in
                        && other.nth != villager.nth
                })
                .filter_map(|other| other.name.split(' ').next())
                .collect();
            for line in villager.homely.iter() {
                let line = crate::spoken::row_said(&line.key, &line.args, "en")
                    .expect("a kin line is a row's");
                assert!(!line.contains("{kin}"), "{line}");
                assert!(
                    housemates.iter().any(|given| line.contains(given)),
                    "{} says '{line}', living with {housemates:?}",
                    villager.name
                );
            }
        }
        assert!(
            homely * 4 > all.len(),
            "{homely} of {} speak of kin",
            all.len()
        );
    }

    /// Spoken to by day a villager greets; from their bed they answer as
    /// somebody woken; and one breath later they say the same again.
    #[test]
    fn a_villager_answers_by_the_hour() {
        for villager in villagers().iter() {
            let noon = at_hour(12.0);
            let said = villager.says(noon).expect("every villager row has lines");
            let words = crate::spoken::row_said(&said.key, &said.args, "en")
                .expect("a greeting is a row's");
            assert!(
                villager.greet.contains(&words) || villager.homely.contains(&said),
                "{words}"
            );
            assert_eq!(
                villager.says(WorldTime::from_days(noon.days() + 1e-5)),
                Some(said)
            );
            let midnight = at_hour(0.0);
            let woken = villager.says(midnight).unwrap();
            let woken = crate::spoken::row_said(&woken.key, &woken.args, "en")
                .expect("a waking line is a row's");
            assert!(
                villager.asleep.contains(&woken),
                "{} says '{woken}' in bed",
                villager.name
            );
        }
        let one = by_slug("villager").remove(0);
        let lines: std::collections::BTreeSet<String> = (0..48)
            .filter_map(|half| one.says(at_hour(7.0 + half as f32 / 6.0)))
            .map(|line| line.key)
            .collect();
        assert!(lines.len() > 1, "one line all day");
    }

    /// The bakery stood where the inn was and the old bakery made a bothy,
    /// the baker works at the new bakery's oven, and the innkeeper, with no
    /// bar to keep, has no place in the village.
    #[test]
    fn a_trade_follows_its_business_to_where_it_is_swapped() {
        use crate::estate::{LotRef, Stand, Swap, Town};
        let town = Town::Row(RowId::of("long-field-village"));
        let built_as = |lot: u16, slug: &str| {
            let lot = LotRef { town, lot };
            Swap::Lot {
                lot,
                to: Some(Stand {
                    building: RowId::of(slug),
                    ..Estate::rows().stand(lot).unwrap()
                }),
            }
        };
        let baker = by_slug("baker").remove(0);
        assert_eq!(baker.works_in, Some(4));
        estate::scoped(Estate::rows(), || {
            estate::change(built_as(4, "bothy"));
            estate::change(built_as(2, "bakery"));
            let baker = by_slug("baker").remove(0);
            assert_eq!(baker.works_in, Some(2));
            let station = baker.station.expect("the baker has an oven");
            assert_eq!(inside(station.at), Some(2));
            let inn = IVec2::new(-30, 22);
            assert!(
                crate::world_to_tile(station.at)
                    .cmplt(inn + IVec2::new(5, 10))
                    .all(),
                "{station:?} is not in the bakery on the inn's lot"
            );
            assert!(
                by_slug("innkeeper").is_empty(),
                "an innkeeper with the inn gone"
            );
        });
        assert_eq!(by_slug("baker").remove(0).works_in, Some(4));
    }

    /// Nobody sets off on the hour together.
    #[test]
    fn a_stop_is_set_off_for_at_staggered_times() {
        let mut changed_at: Vec<i32> = by_slug("villager")
            .iter()
            .filter_map(|villager| {
                (0..120)
                    .map(|minute| at_hour(6.0 + minute as f32 / 60.0))
                    .position(|now| villager.doing(now) == Doing::Square)
                    .map(|minute| minute as i32)
            })
            .collect();
        changed_at.dedup();
        assert!(changed_at.len() > 1, "everybody left at once");
    }

    #[test]
    fn a_foe_seen_sends_a_villager_in_and_one_heard_of_takes_a_second() {
        let at = Vec2::ZERO;
        let far = Vec2::new(HEARS_THE_ALARM * 0.5, 0.0);
        let mut heart = Heart::default();
        let mut frights = Frights::default();
        assert!(!frighten(&mut heart, &mut frights, at, None, &[(1, far)]));
        assert!(
            !frighten(&mut heart, &mut frights, at, None, &[(1, far)]),
            "the same alarm heard again counted twice"
        );
        assert!(!frighten(&mut heart, &mut frights, at, None, &[]));
        assert!(
            !frighten(&mut heart, &mut frights, at, None, &[(1, far)]),
            "an alarm that let up a moment counted twice"
        );
        assert!(frighten(
            &mut heart,
            &mut frights,
            at,
            None,
            &[(1, far), (2, far)]
        ));
        let mut heart = Heart::default();
        let mut frights = Frights::default();
        assert!(frighten(
            &mut heart,
            &mut frights,
            at,
            Some((1, SEES_A_FOE * 0.5)),
            &[(1, at)]
        ));
        let mut heart = Heart::default();
        let deaf = Vec2::new(HEARS_THE_ALARM * 1.5, 0.0);
        assert!(!frighten(
            &mut heart,
            &mut Frights::default(),
            at,
            Some((1, SEES_A_FOE * 1.5)),
            &[(1, deaf)]
        ));
        assert_eq!(
            heart.left(),
            1.0,
            "a foe out of sight and earshot frightened them"
        );
    }

    #[test]
    fn a_villager_of_more_will_stays_out_longer_under_the_same_alarm() {
        let steady = crate::heart::rule().steady;
        let alarm = [(1, Vec2::new(HEARS_THE_ALARM * 0.5, 0.0))];
        let mut bold = Heart::of_will(Some(steady));
        let mut faint = Heart::of_will(Some(steady / 2.0));
        assert!(!frighten(
            &mut bold,
            &mut Frights::default(),
            Vec2::ZERO,
            None,
            &alarm
        ));
        assert!(
            frighten(
                &mut faint,
                &mut Frights::default(),
                Vec2::ZERO,
                None,
                &alarm
            ),
            "half the will stood the same alarm"
        );
    }

    #[test]
    fn a_villager_comes_out_once_no_foe_has_been_about_a_while() {
        let mut heart = Heart::default();
        let mut frights = Frights::default();
        let near = Some((1, SEES_A_FOE * 0.5));
        assert!(frighten(&mut heart, &mut frights, Vec2::ZERO, near, &[]));
        for _ in 0..600 {
            heart.pass(1.0);
            frighten(&mut heart, &mut frights, Vec2::ZERO, near, &[]);
        }
        assert!(heart.broken(), "came out with the foe still by them");
        let mut waited = 0;
        while frighten(&mut heart, &mut frights, Vec2::ZERO, None, &[]) && waited < 600 {
            heart.pass(1.0);
            waited += 1;
        }
        assert!(!heart.broken(), "never came out");
        assert!(waited < 60, "kept in {waited}s after the foe went");
    }
}
