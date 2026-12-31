//! The driver's shift: where they drove, what they took, and what they noted.

use std::{io, path::Path, sync::mpsc::Receiver};

use serde::{Deserialize, Serialize};

use crate::{
    geo::{Geo, METRES_PER_MILE},
    note::{About, Note, names_a_place, read_clock},
    offer::{Offer, Said, Terms, Verdict, Watcher, Worth},
    store::{Store, Tally},
};

/// A fix vaguer than this says nothing about distance.
const VAGUE_M: f64 = 50.0;
/// Standing still, fixes wander about this far.
const JITTER_M: f64 = 12.0;
/// 134 mph: a jump, not a drive.
const TOO_FAST_MPS: f64 = 60.0;
/// Reads with no text at all before saying the shared app hides its screen.
const BLANK_READS: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fix {
    pub at: Geo,
    pub accuracy_m: f64,
    pub ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    ToPickup,
    ToDropoff,
    Delivered,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub id: u64,
    pub offer: Offer,
    pub stage: Stage,
    pub taken_ms: i64,
    pub ended_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shift {
    #[serde(default)]
    pub id: u64,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub metres: f64,
    pub orders: Vec<Order>,
    /// By name, so that it is still told once the car is gone.
    pub car: Option<String>,
    /// What a mile cost then. Shifts from before cars were kept go by today's terms.
    pub cost_per_mile: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Car {
    pub id: u64,
    pub name: String,
    pub cost_per_mile: f64,
}

/// Who drives, and in what. Stays on this device, signed in or not.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Driver {
    pub name: String,
    /// The one in use; its cost is the one in `Terms`.
    pub car: Option<u64>,
    pub cars: Vec<Car>,
}

impl Driver {
    pub fn in_use(&self) -> Option<&Car> {
        self.cars.iter().find(|c| Some(c.id) == self.car)
    }
}

#[derive(Serialize)]
pub struct Snapshot<'a> {
    pub on_shift: bool,
    pub started_ms: i64,
    pub miles: f64,
    pub earned: f64,
    pub net: f64,
    pub delivered: usize,
    pub fix: Option<Fix>,
    pub offer: Option<(&'a Offer, Worth)>,
    pub order: Option<&'a Order>,
    /// Notes on where the offer, else the order, is picked up.
    pub about: Vec<About>,
    pub terms: Terms,
    pub driver: &'a Driver,
    pub screen_blank: bool,
    pub save_failed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sum {
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub miles: f64,
    pub earned: f64,
    /// After what the car costs at today's terms.
    pub net: f64,
    pub delivered: usize,
    pub car: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct History {
    pub week: Sum,
    pub shifts: Vec<Sum>,
}

/// Everything the notes screen shows.
#[derive(Debug, Serialize)]
pub struct Notebook<'a> {
    pub notes: Vec<&'a Note>,
    /// Pickups so far, latest first.
    pub places: Vec<String>,
}

pub struct Session {
    store: Store,
    terms: Terms,
    last_order: u64,
    /// The latest; the ones before it are in `store.past()`.
    shift: Option<Shift>,
    notes: Vec<Note>,
    driver: Driver,
    watcher: Watcher,
    /// And when it was read.
    offer: Option<(Offer, i64)>,
    fix: Option<Fix>,
    /// Where the last counted stretch ended.
    anchor: Option<Fix>,
    blank_reads: u32,
    /// Minutes the driver's clock is ahead of UTC.
    pub zone_min: i32,
}

impl Session {
    pub fn open(dir: &Path) -> io::Result<Self> {
        let (store, kept) = Store::open(dir)?;
        Ok(Self {
            store,
            terms: kept.terms,
            last_order: kept.last_order,
            shift: kept.shift,
            notes: kept.notes,
            driver: kept.driver,
            watcher: Watcher::default(),
            offer: None,
            fix: None,
            anchor: None,
            blank_reads: 0,
            zone_min: 0,
        })
    }

    fn shift(&mut self) -> Option<&mut Shift> {
        self.shift.as_mut().filter(|s| s.ended_ms.is_none())
    }

    fn save_shift(&self) {
        if let Some(s) = &self.shift {
            self.store.shift(s);
        }
    }

    /// Hears whether all is saved; wait for it only where the app may end.
    pub fn flush(&self) -> Receiver<bool> {
        // Miles since the last half kilometre.
        self.save_shift();
        self.store.flush()
    }

    /// Differs once the disk has news.
    pub fn changed(&self) -> i64 {
        self.store.changed()
    }

    pub fn start(&mut self, now_ms: i64) {
        if self.shift().is_none() {
            let before = self.shift.take();
            if let Some(s) = &before {
                self.store.past().shifts.push(Tally::from(s));
            }
            self.shift = Some(Shift {
                id: before.map_or(0, |s| s.id) + 1,
                started_ms: now_ms,
                car: self.driver.in_use().map(|c| c.name.clone()),
                cost_per_mile: Some(self.terms.cost_per_mile),
                ..Shift::default()
            });
            self.anchor = None;
            self.save_shift();
        }
    }

    pub fn stop(&mut self, now_ms: i64) {
        if let Some(s) = self.shift() {
            s.ended_ms = Some(now_ms);
            self.offer = None;
            self.save_shift();
            self.store.addresses(self.shift.as_ref());
        }
    }

    /// Miles count only on shift.
    pub fn moved(&mut self, fix: Fix) {
        if fix.accuracy_m > VAGUE_M {
            return;
        }
        self.fix = Some(fix);
        let Some(from) = self.anchor else {
            self.anchor = Some(fix);
            return;
        };
        let metres = from.at.metres_to(fix.at);
        if metres < JITTER_M.max(fix.accuracy_m) {
            return;
        }
        let secs = (fix.ms - from.ms) as f64 / 1000.0;
        self.anchor = Some(fix);
        if secs <= 0.0 || metres / secs > TOO_FAST_MPS {
            return;
        }
        if let Some(s) = self.shift() {
            let before = s.metres;
            s.metres += metres;
            if (before / 500.0).floor() != (s.metres / 500.0).floor() {
                self.save_shift();
            }
        }
    }

    /// The text of one frame.
    pub fn screen(&mut self, lines: &[&str], now_ms: i64) -> Said {
        if self.shift().is_none() {
            return Said::Nothing;
        }
        self.blank_reads = if lines.is_empty() {
            self.blank_reads + 1
        } else {
            0
        };
        let said = self.watcher.see(lines, now_ms);
        if let Said::New(offer) = &said {
            self.offer = Some((offer.clone(), now_ms));
        }
        said
    }

    pub fn terms(&self) -> &Terms {
        &self.terms
    }

    /// Takes an offer: the one on screen, or one typed in.
    pub fn take(&mut self, offer: Offer, now_ms: i64) -> Option<u64> {
        let id = self.last_order + 1;
        let order = Order {
            id,
            offer,
            stage: Stage::ToPickup,
            taken_ms: now_ms,
            ended_ms: None,
        };
        let shift = self.shift()?;
        shift.orders.push(order.clone());
        let shift = shift.id;
        self.last_order = id;
        self.offer = None;
        self.store.past().picked_up(&order.offer.pickup);
        // Before the order, so that no open order is kept without its address.
        self.store.addresses(self.shift.as_ref());
        self.store.order(shift, &order);
        Some(id)
    }

    pub fn take_shown(&mut self, now_ms: i64) -> Option<u64> {
        let (offer, _) = self.offer.clone()?;
        self.take(offer, now_ms)
    }

    pub fn dismiss(&mut self) {
        self.offer = None;
    }

    /// Picked up, then delivered.
    pub fn advance(&mut self, id: u64, now_ms: i64) {
        self.change(id, |o| match o.stage {
            Stage::ToPickup => o.stage = Stage::ToDropoff,
            _ => end(o, Stage::Delivered, now_ms),
        });
    }

    pub fn cancel(&mut self, id: u64, now_ms: i64) {
        self.change(id, |o| end(o, Stage::Cancelled, now_ms));
    }

    fn change(&mut self, id: u64, f: impl FnOnce(&mut Order)) {
        let open = |o: &&mut Order| o.id == id && o.ended_ms.is_none();
        let Some(s) = self.shift() else { return };
        let shift = s.id;
        if let Some(o) = s.orders.iter_mut().find(open) {
            f(o);
            let o = o.clone();
            self.store.order(shift, &o);
            self.store.addresses(self.shift.as_ref());
            self.save_shift();
        }
    }

    /// The car in use costs what the terms say.
    pub fn set_terms(&mut self, terms: Terms) {
        self.terms = Terms {
            cost_per_mile: sane(terms.cost_per_mile),
            want_per_mile: sane(terms.want_per_mile),
            want_per_hour: sane(terms.want_per_hour),
        };
        self.store.terms(self.terms);
        let cost = self.terms.cost_per_mile;
        if let Some(c) = self
            .driver
            .cars
            .iter_mut()
            .find(|c| Some(c.id) == self.driver.car)
        {
            c.cost_per_mile = cost;
            self.store.car(c);
        }
        self.shift_uses_car();
    }

    /// A running shift counts as driven in one car, the one picked last.
    fn shift_uses_car(&mut self) {
        let car = self.driver.in_use().map(|c| c.name.clone());
        let cost = self.terms.cost_per_mile;
        if let Some(s) = self.shift() {
            s.car = car;
            s.cost_per_mile = Some(cost);
            self.save_shift();
        }
    }

    pub fn driver(&self) -> &Driver {
        &self.driver
    }

    pub fn set_name(&mut self, name: &str) {
        self.driver.name = name.trim().into();
        self.store.driver(&self.driver);
    }

    /// Changes car `id`, or adds one when there is none. The first is used at once.
    pub fn save_car(&mut self, id: u64, name: &str, cost: f64) -> Result<(), &'static str> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Write the car's name.");
        }
        let car = |id| Car {
            id,
            name: name.into(),
            cost_per_mile: sane(cost),
        };
        let cars = &mut self.driver.cars;
        let car = if let Some(c) = cars.iter_mut().find(|c| c.id == id) {
            *c = car(id);
            c.clone()
        } else {
            let c = car(cars.iter().map(|c| c.id).max().unwrap_or(0) + 1);
            cars.push(c.clone());
            c
        };
        self.store.car(&car);
        if self.driver.cars.len() == 1 || self.driver.car == Some(car.id) {
            self.use_car(car.id);
        }
        Ok(())
    }

    pub fn use_car(&mut self, id: u64) {
        let Some(car) = self.driver.cars.iter().find(|c| c.id == id) else {
            return;
        };
        let cost_per_mile = car.cost_per_mile;
        self.driver.car = Some(id);
        self.store.driver(&self.driver);
        self.set_terms(Terms {
            cost_per_mile,
            ..self.terms
        });
    }

    /// Shifts driven in it keep its name and cost.
    pub fn remove_car(&mut self, id: u64) {
        self.driver.cars.retain(|c| c.id != id);
        self.store.remove_car(id);
        if self.driver.car == Some(id) {
            self.driver.car = None;
            self.store.driver(&self.driver);
        }
    }

    /// Changes note `id`, or adds one when there is none. Says what is missing.
    pub fn save_note(
        &mut self,
        id: u64,
        [place, words, stops]: [&str; 3],
        only_here: bool,
        now_ms: i64,
    ) -> Result<(), &'static str> {
        let (place, words, stops) = (place.trim(), words.trim(), stops.trim());
        if !names_a_place(place) {
            return Err("Write the restaurant's name.");
        }
        let stops = match stops {
            "" => None,
            t => Some(read_clock(t).ok_or("Write the time like 11 AM.")?),
        };
        if words.is_empty() && stops.is_none() {
            return Err("Write a note or a time.");
        }
        let at = self.notes.iter().position(|n| n.id == id);
        let here = at
            .and_then(|i| self.notes[i].near)
            .or(self.fix.map(|f| f.at));
        if only_here && here.is_none() {
            return Err("Your location is not known yet.");
        }
        let note = Note {
            id: at.map_or_else(
                || self.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1,
                |_| id,
            ),
            place: place.into(),
            words: words.into(),
            stops,
            near: here.filter(|_| only_here),
            changed_ms: now_ms,
        };
        self.store.note(&note);
        match at {
            Some(i) => self.notes[i] = note,
            None => self.notes.push(note),
        }
        Ok(())
    }

    pub fn remove_note(&mut self, id: u64) {
        self.notes.retain(|n| n.id != id);
        self.store.remove_note(id);
    }

    pub fn notebook(&self) -> Notebook<'_> {
        let mut notes: Vec<_> = self.notes.iter().collect();
        notes.sort_by_cached_key(|n| (n.place.to_lowercase(), n.id));
        Notebook {
            notes,
            places: self.store.past().pickups.clone(),
        }
    }

    fn about(&self, offer: &Offer, seen_ms: Option<i64>) -> Vec<About> {
        let here = self.fix.map(|f| f.at);
        let minute = seen_ms.map(|ms| {
            (ms.div_euclid(60_000) + i64::from(self.zone_min)).rem_euclid(24 * 60) as i32
        });
        let mut all: Vec<_> = self
            .notes
            .iter()
            .filter(|n| n.is_about(&offer.pickup, here))
            .map(|n| About {
                id: n.id,
                words: n.words.clone(),
                hurry: minute.and_then(|m| n.hurry(m, offer.minutes)),
            })
            .collect();
        all.sort_by_key(|a| a.hurry.is_none());
        all
    }

    /// Title and text of the notice over another app.
    pub fn notice(&self, offer: &Offer, now_ms: i64) -> (String, String) {
        let (mut title, mut text) = glance(offer, &offer.worth(&self.terms));
        let about = self.about(offer, Some(now_ms));
        if let Some(hurry) = about.iter().find_map(|a| a.hurry.as_ref()) {
            title = format!("{hurry}. {title}");
        }
        if let Some(a) = about.iter().find(|a| !a.words.is_empty()) {
            // In place of the price: beside a long note, one would wrap to a line
            // of its own and be read back off the screen as the offer's.
            let words: String = a.words.chars().filter(|c| *c != '$').take(80).collect();
            text = format!("Note: {words}");
        }
        (title, text)
    }

    pub fn snapshot(&self) -> Snapshot<'_> {
        let last = self.shift.as_ref();
        let sum = last.map(|s| self.sum(&s.into())).unwrap_or_default();
        let order = last.and_then(|s| s.orders.iter().find(|o| o.ended_ms.is_none()));
        Snapshot {
            on_shift: last.is_some_and(|s| s.ended_ms.is_none()),
            started_ms: sum.started_ms,
            miles: sum.miles,
            earned: sum.earned,
            net: sum.net,
            delivered: sum.delivered,
            fix: self.fix,
            offer: self.offer.as_ref().map(|(o, _)| (o, o.worth(&self.terms))),
            order,
            about: match (&self.offer, order) {
                (Some((offer, seen)), _) => self.about(offer, Some(*seen)),
                (None, Some(o)) => self.about(&o.offer, None),
                (None, None) => Vec::new(),
            },
            terms: self.terms,
            driver: &self.driver,
            screen_blank: self.blank_reads >= BLANK_READS,
            save_failed: self.store.failed(),
        }
    }

    fn sum(&self, t: &Tally) -> Sum {
        let cost = t.cost_per_mile.unwrap_or(self.terms.cost_per_mile);
        let (earned, miles) = (t.cents as f64 / 100.0, t.metres / METRES_PER_MILE);
        Sum {
            started_ms: t.started_ms,
            ended_ms: t.ended_ms,
            miles,
            earned,
            net: earned - miles * cost,
            delivered: t.delivered,
            car: t.car.clone(),
        }
    }

    /// The latest shifts, newest first, and what all since `week_ms` add up to.
    /// One that ended with nothing driven or delivered is not listed.
    pub fn history(&self, most: usize, week_ms: i64) -> History {
        let mut week = Sum::default();
        let past = self.store.past();
        let now = self.shift.as_ref().map(Tally::from);
        let recent = now
            .iter()
            .chain(past.shifts.iter().rev())
            .map(|t| self.sum(t));
        for s in recent.clone().take_while(|s| s.started_ms >= week_ms) {
            week.miles += s.miles;
            week.earned += s.earned;
            week.net += s.net;
            week.delivered += s.delivered;
        }
        History {
            week,
            shifts: recent
                .filter(|s| s.ended_ms.is_none() || s.delivered > 0 || s.miles >= 0.05)
                .take(most)
                .collect(),
        }
    }
}

fn sane(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1000.0)
    } else {
        0.0
    }
}

/// The customer's address is not ours to keep once the order is over.
fn end(o: &mut Order, stage: Stage, now_ms: i64) {
    o.stage = stage;
    o.ended_ms = Some(now_ms);
    o.offer.dropoff.clear();
}

/// The line a driver reads at a glance over another app.
pub fn glance(offer: &Offer, worth: &Worth) -> (String, String) {
    let word = match worth.verdict {
        Verdict::Good => "Good",
        Verdict::Fair => "Fair",
        Verdict::Poor => "Poor",
    };
    let pay = f64::from(offer.pay_cents) / 100.0;
    (
        format!(
            "{word}: {}/mi, {}/h",
            money(worth.per_mile, 2),
            money(worth.per_hour, 0)
        ),
        format!(
            "{} for {:.1} mi and {} min, {} after car costs",
            money(pay, 2),
            offer.miles,
            offer.minutes,
            money(worth.net, 2)
        ),
    )
}

fn money(v: f64, places: usize) -> String {
    let size = format!("{:.places$}", v.abs());
    let nothing = size.chars().all(|c| matches!(c, '0' | '.'));
    format!("{}${size}", if v < 0.0 && !nothing { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn fix(lat: f64, accuracy_m: f64, secs: i64) -> Fix {
        Fix {
            at: Geo { lat, lon: -95.37 },
            accuracy_m,
            ms: secs * 1000,
        }
    }

    fn offer() -> Offer {
        Offer {
            pay_cents: 743,
            miles: 5.4,
            minutes: 22,
            pickup: "Tacos".into(),
            dropoff: "12 Elm St".into(),
        }
    }

    #[test]
    fn miles_leave_out_jitter_jumps_and_vague_fixes() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.start(0);
        s.moved(fix(29.76, 5.0, 0));
        s.moved(fix(29.760_05, 5.0, 10));
        s.moved(fix(29.80, 400.0, 20));
        assert_eq!(s.snapshot().miles, 0.0);
        s.moved(fix(29.77, 5.0, 60));
        let miles = s.snapshot().miles;
        assert!((miles - 0.691).abs() < 0.005, "{miles}");
        s.moved(fix(30.10, 5.0, 61));
        assert_eq!(s.snapshot().miles, miles, "a jump is not driven");
        s.stop(62_000);
        s.moved(fix(30.11, 5.0, 120));
        assert_eq!(s.snapshot().miles, miles, "off shift");
        s.start(130_000);
        s.moved(fix(30.11, 5.0, 130));
        s.moved(fix(30.112, 5.0, 160));
        let miles = s.snapshot().miles;
        assert!(miles > 0.1);
        assert!(s.flush().recv().unwrap());
        let on_disk = Session::open(dir.path()).unwrap();
        assert_eq!(on_disk.snapshot().miles, miles, "saved wherever the car is");
    }

    #[test]
    fn slow_driving_still_adds_up() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.start(0);
        for i in 0..=100 {
            s.moved(fix(29.76 + f64::from(i) * 0.000_05, 5.0, i64::from(i) * 5));
        }
        let metres = s.snapshot().miles * METRES_PER_MILE;
        assert!((metres - 556.0).abs() < 15.0, "{metres}");
    }

    #[test]
    fn a_shift_survives_the_app_and_forgets_the_address() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.start(0);
        let id = s.take(offer(), 1).unwrap();
        s.advance(id, 2);
        s.flush().recv().unwrap();
        for file in ["geoatlas.db", "geoatlas.db-wal"] {
            let bytes = fs::read(dir.path().join(file)).unwrap();
            assert!(!bytes.windows(3).any(|w| w == b"Elm"), "never in {file}");
        }
        drop(s);
        let mut s = Session::open(dir.path()).unwrap();
        let order = s.snapshot().order.unwrap().clone();
        assert_eq!(order.stage, Stage::ToDropoff);
        assert_eq!(order.offer.dropoff, "12 Elm St");
        s.advance(id, 3);
        let snap = s.snapshot();
        assert_eq!(
            (snap.delivered, snap.earned, snap.on_shift),
            (1, 7.43, true)
        );
        drop(s);
        for file in fs::read_dir(dir.path()).unwrap() {
            let bytes = fs::read(file.unwrap().path()).unwrap();
            assert!(!bytes.windows(3).any(|w| w == b"Elm"));
        }
    }

    #[test]
    fn a_week_adds_up_its_own_shifts_only() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        for start in [0, 1000, 2000] {
            s.start(start);
            let id = s.take(offer(), start + 1).unwrap();
            s.advance(id, start + 2);
            s.advance(id, start + 3);
            s.stop(start + 4);
        }
        let h = s.history(2, 1000);
        assert_eq!((h.week.delivered, h.week.earned), (2, 14.86));
        let starts: Vec<_> = h.shifts.iter().map(|s| s.started_ms).collect();
        assert_eq!(starts, [2000, 1000], "newest first");
        drop(s);
        let s = Session::open(dir.path()).unwrap();
        s.flush().recv().unwrap();
        let again = s.history(2, 1000);
        assert_eq!(
            (again.week, again.shifts),
            (h.week, h.shifts),
            "and after a restart"
        );
    }

    #[test]
    fn an_empty_shift_is_listed_only_while_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.start(0);
        assert_eq!(s.history(9, 0).shifts.len(), 1);
        s.stop(10);
        assert!(s.history(9, 0).shifts.is_empty());
    }

    #[test]
    fn a_cancelled_order_earns_nothing_and_stays_ended() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.start(0);
        let id = s.take(offer(), 1).unwrap();
        s.cancel(id, 2);
        s.advance(id, 3);
        let snap = s.snapshot();
        assert!(snap.earned == 0.0 && snap.order.is_none());
    }

    #[test]
    fn an_unreadable_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("shifts.json"), "{half").unwrap();
        Session::open(dir.path()).unwrap().start(0);
        assert_eq!(
            fs::read_to_string(dir.path().join("shifts.unreadable.json")).unwrap(),
            "{half"
        );
    }

    #[test]
    fn the_screen_is_read_only_on_shift_and_a_hidden_one_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        let card = ["$10.00", "20 min (4 mi) total", "Tacos", "Main St & Elm St"];
        for t in 0..3 {
            assert_eq!(s.screen(&card, t), Said::Nothing);
        }
        s.start(0);
        assert_eq!(s.screen(&card, 10), Said::Nothing);
        let Said::New(o) = s.screen(&card, 11) else {
            panic!("not told")
        };
        assert_eq!(glance(&o, &o.worth(s.terms())).0, "Good: $2.50/mi, $26/h");
        assert_eq!(
            [money(-0.02, 0), money(-0.1, 2), money(3.0, 2)],
            ["$0", "-$0.10", "$3.00"]
        );
        assert!(s.take_shown(12).is_some() && s.take_shown(13).is_none());
        for t in 0..8 {
            s.screen(&[], 20 + t);
        }
        assert!(s.snapshot().screen_blank);
    }

    #[test]
    fn a_note_is_told_with_the_offer_it_is_about() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        s.zone_min = -360;
        s.start(0);
        let mut save = |id, what, here| s.save_note(id, what, here, 0);
        assert!(save(0, ["", "x", ""], false).is_err());
        assert!(save(0, ["Tacos", "", ""], false).is_err());
        assert!(save(0, ["Tacos", "x", "11"], false).is_err());
        assert!(save(0, ["Tacos", "x", ""], true).is_err(), "no location");
        save(0, ["Tacos", "Costs $5.00 to park", ""], false).unwrap();
        save(0, ["Tacos", "Breakfast ends", "11am"], false).unwrap();
        save(0, ["Pizza", "Slow", ""], false).unwrap();
        save(1, ["Tacos", "Park behind for $5.00", ""], false).unwrap();
        s.remove_note(3);
        drop(s);

        let mut s = Session::open(dir.path()).unwrap();
        s.zone_min = -360;
        assert_eq!(s.notebook().notes.len(), 2);
        // 10:45 in Houston.
        let now = (16 * 60 + 45) * 60_000;
        let card = ["$10.00", "20 min (4 mi) total", "Tacos (Main St)", "Elm St"];
        s.screen(&card, now);
        let Said::New(o) = s.screen(&card, now + 700) else {
            panic!("not told")
        };
        let about = s.snapshot().about;
        assert_eq!(about[0].hurry.as_deref(), Some("15 min to 11:00 AM"));
        assert_eq!((about.len(), &about[1].hurry), (2, &None));
        let (title, text) = s.notice(&o, now);
        assert_eq!(title, "15 min to 11:00 AM. Good: $2.50/mi, $26/h");
        assert_eq!(text, "Note: Breakfast ends");
        s.remove_note(2);
        assert_eq!(s.notice(&o, now).1, "Note: Park behind for 5.00");

        s.take_shown(now + 1000);
        assert_eq!(s.snapshot().about.len(), 1, "it stays with the order");
        assert_eq!(s.notebook().places, ["Tacos (Main St)"]);
    }

    #[test]
    fn a_shift_keeps_its_car_and_what_a_mile_cost() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Session::open(dir.path()).unwrap();
        assert!(s.save_car(0, " ", 0.2).is_err());
        s.save_car(0, "Civic", 0.2).unwrap();
        s.save_car(0, "Truck", 0.8).unwrap();
        assert_eq!((s.driver().car, s.terms().cost_per_mile), (Some(1), 0.2));
        s.start(0);
        s.moved(fix(29.76, 5.0, 0));
        s.moved(fix(29.80, 5.0, 300));
        s.stop(400_000);
        let first = s.snapshot().net;
        assert!((first + 2.764 * 0.2).abs() < 0.01, "{first}");
        s.use_car(2);
        s.set_name(" Ann ");
        assert_eq!(s.terms().cost_per_mile, 0.8);
        assert_eq!(s.snapshot().net, first, "an ended shift stays as it was");
        s.start(500_000);
        s.set_terms(Terms {
            cost_per_mile: 0.7,
            ..Terms::default()
        });
        s.remove_car(1);
        let driver = s.driver().clone();
        assert_eq!(driver.in_use().unwrap().cost_per_mile, 0.7);
        drop(s);

        let mut s = Session::open(dir.path()).unwrap();
        s.flush().recv().unwrap();
        assert_eq!((s.driver(), driver.name.as_str()), (&driver, "Ann"));
        let shifts = s.history(9, 0).shifts;
        assert_eq!(shifts[0].car.as_deref(), Some("Truck"));
        assert_eq!(
            (shifts[1].car.as_deref(), shifts[1].net),
            (Some("Civic"), first)
        );
        s.remove_car(2);
        assert_eq!((s.driver().car, s.terms().cost_per_mile), (None, 0.7));
    }
}
