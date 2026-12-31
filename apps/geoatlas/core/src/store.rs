//! The driver's records, in a database on a thread of its own.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::Receiver},
    time::Duration,
};

use embeddb::{BackgroundDb, EmbedRow, EmbedValue, Writes};
use serde::{Deserialize, Serialize};

use crate::{
    geo::Geo,
    note::Note,
    offer::{Offer, Terms},
    session::{Car, Driver, Order, Shift, Stage},
};

const FILE: &str = "geoatlas.db";
/// Customers' addresses, of open orders only: a database keeps traces of what it
/// deleted, a deleted file does not.
const ADDRESSES: &str = "open-orders.json";
/// What shifts were kept in before the database.
const OLD: &str = "shifts.json";
const PATIENCE: Duration = Duration::from_secs(10);

/// A released one never changes. The first files were made without `embeddb` and
/// have these tables already, hence IF NOT EXISTS.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE IF NOT EXISTS terms (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        cost_per_mile REAL NOT NULL, want_per_mile REAL NOT NULL, want_per_hour REAL NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS shifts (
        id INTEGER PRIMARY KEY, started_ms INTEGER NOT NULL, ended_ms INTEGER, metres REAL NOT NULL
    ) STRICT;
    CREATE TABLE IF NOT EXISTS orders (
        id INTEGER PRIMARY KEY, shift INTEGER NOT NULL,
        pay_cents INTEGER NOT NULL, miles REAL NOT NULL, minutes INTEGER NOT NULL,
        pickup TEXT NOT NULL, dropoff TEXT NOT NULL,
        stage TEXT NOT NULL, taken_ms INTEGER NOT NULL, ended_ms INTEGER
    ) STRICT;
    CREATE INDEX IF NOT EXISTS orders_shift ON orders (shift);
    CREATE TABLE IF NOT EXISTS notes (
        id INTEGER PRIMARY KEY, place TEXT NOT NULL, words TEXT NOT NULL,
        stops INTEGER, lat REAL, lon REAL, changed_ms INTEGER NOT NULL
    ) STRICT;
", "
    CREATE TABLE driver (id INTEGER PRIMARY KEY CHECK (id = 1), name TEXT NOT NULL, car INTEGER) STRICT;
    CREATE TABLE cars (id INTEGER PRIMARY KEY, name TEXT NOT NULL, cost_per_mile REAL NOT NULL) STRICT;
    ALTER TABLE shifts ADD COLUMN car TEXT;
    ALTER TABLE shifts ADD COLUMN cost_per_mile REAL;
"];

type Statement = (&'static str, Vec<EmbedValue>);
type Addresses = BTreeMap<u64, String>;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Old {
    terms: Terms,
    next_id: u64,
    shifts: Vec<Shift>,
}

/// What must be known before the first screen.
#[derive(Default)]
pub struct Opened {
    pub terms: Terms,
    pub last_order: u64,
    pub shift: Option<Shift>,
    pub notes: Vec<Note>,
    pub driver: Driver,
}

/// An ended shift, added up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub metres: f64,
    pub cents: i64,
    pub delivered: usize,
    pub car: Option<String>,
    pub cost_per_mile: Option<f64>,
}

impl From<&Shift> for Tally {
    fn from(s: &Shift) -> Self {
        let done = s.orders.iter().filter(|o| o.stage == Stage::Delivered);
        Self {
            started_ms: s.started_ms,
            ended_ms: s.ended_ms,
            metres: s.metres,
            cents: done.clone().map(|o| i64::from(o.offer.pay_cents)).sum(),
            delivered: done.count(),
            car: s.car.clone(),
            cost_per_mile: s.cost_per_mile,
        }
    }
}

/// Comes from the disk after the first screen.
#[derive(Default)]
pub struct Past {
    /// Oldest first.
    pub shifts: Vec<Tally>,
    /// Latest first.
    pub pickups: Vec<String>,
}

impl Past {
    /// The driver may have started a shift while the older ones were read.
    fn add_shifts(&mut self, mut older: Vec<Tally>) {
        older.append(&mut self.shifts);
        self.shifts = older;
    }

    fn add_pickups(&mut self, mut older: Vec<String>) {
        older.retain(|p| !self.pickups.contains(p));
        self.pickups.append(&mut older);
    }

    pub fn picked_up(&mut self, place: &str) {
        if !place.is_empty() {
            self.pickups.retain(|p| p != place);
            self.pickups.insert(0, place.to_owned());
        }
    }
}

fn lock(past: &Mutex<Past>) -> MutexGuard<'_, Past> {
    past.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Store {
    db: BackgroundDb,
    dir: PathBuf,
    past: Arc<Mutex<Past>>,
}

impl Store {
    pub fn open(dir: &Path) -> io::Result<(Self, Opened)> {
        let old = old(dir)?;
        let store = Self {
            db: BackgroundDb::open(dir.join(FILE), MIGRATIONS).map_err(io::Error::other)?,
            dir: dir.to_owned(),
            past: Arc::default(),
        };
        let (mut opened, empty) = store.opened()?;
        if let Some(old) = old.as_ref().filter(|_| empty) {
            store.take_over(old);
            if !store.saved() {
                return Err(io::Error::other("the old shifts could not be saved"));
            }
            opened = store.opened()?.0;
        }
        store.find_addresses(&mut opened, old.as_ref());
        if let Some(old) = old
            && store.saved()
        {
            // All of it is in the database, so a full disk waits for the next start.
            let _ = retire(dir, old);
        }
        store.read_past(opened.shift.as_ref().map_or(0, |s| s.id));
        Ok((store, opened))
    }

    fn saved(&self) -> bool {
        self.flush().recv_timeout(PATIENCE).unwrap_or(false)
    }

    /// Hears whether everything asked for so far is on the disk.
    pub fn flush(&self) -> Receiver<bool> {
        self.db.flush()
    }

    pub fn failed(&self) -> bool {
        self.db.failed()
    }

    /// Differs once the thread has news.
    pub fn changed(&self) -> i64 {
        self.db.changed()
    }

    pub fn past(&self) -> MutexGuard<'_, Past> {
        lock(&self.past)
    }

    fn rows(&self, sql: &'static str, params: Vec<EmbedValue>) -> io::Result<Vec<EmbedRow>> {
        let found = self.db.read_now(sql, params).map_err(io::Error::other)?;
        Ok(found.rows)
    }

    /// And whether nothing was ever kept in it.
    fn opened(&self) -> io::Result<(Opened, bool)> {
        let terms = self.rows(
            "SELECT cost_per_mile, want_per_mile, want_per_hour FROM terms",
            vec![],
        )?;
        let shift = self.rows(
            "SELECT id, started_ms, ended_ms, metres, car, cost_per_mile FROM shifts ORDER BY id DESC LIMIT 1",
            vec![],
        )?;
        let empty = terms.is_empty() && shift.is_empty();
        let mut shift = shift.first().map(|r| Shift {
            id: int(r, 0) as u64,
            started_ms: int(r, 1),
            ended_ms: r.as_i64(2),
            metres: real(r, 3),
            car: r.as_str(4).map(str::to_owned),
            cost_per_mile: r.as_f64(5),
            orders: Vec::new(),
        });
        if let Some(s) = &mut shift {
            let orders = self.rows(
                "SELECT id, pay_cents, miles, minutes, pickup, dropoff, stage, taken_ms, ended_ms
                 FROM orders WHERE shift = ?1 ORDER BY id",
                vec![id(s.id)],
            )?;
            s.orders = orders.iter().map(order).collect();
        }
        let last = self.rows("SELECT COALESCE(MAX(id), 0) FROM orders", vec![])?;
        let notes = self.rows(
            "SELECT id, place, words, stops, lat, lon, changed_ms FROM notes",
            vec![],
        )?;
        let driver = self.rows("SELECT name, car FROM driver", vec![])?;
        let cars = self.rows(
            "SELECT id, name, cost_per_mile FROM cars ORDER BY id",
            vec![],
        )?;
        let opened = Opened {
            terms: terms.first().map_or_else(Terms::default, |r| Terms {
                cost_per_mile: real(r, 0),
                want_per_mile: real(r, 1),
                want_per_hour: real(r, 2),
            }),
            last_order: last.first().map_or(0, |r| int(r, 0) as u64),
            shift,
            notes: notes.iter().map(note).collect(),
            driver: Driver {
                name: driver.first().map(|r| text(r, 0)).unwrap_or_default(),
                car: driver.first().and_then(|r| r.as_i64(1)).map(|n| n as u64),
                cars: cars
                    .iter()
                    .map(|r| Car {
                        id: int(r, 0) as u64,
                        name: text(r, 1),
                        cost_per_mile: real(r, 2),
                    })
                    .collect(),
            },
        };
        Ok((opened, empty))
    }

    /// The first database had them in its rows, and the old file too.
    fn find_addresses(&self, opened: &mut Opened, old: Option<&Old>) {
        let file = self.dir.join(ADDRESSES);
        let kept: Addresses = fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let before = |id| {
            old.into_iter()
                .flat_map(|o| &o.shifts)
                .flat_map(|s| &s.orders)
                .find(|o| o.id == id)
                .map(|o| o.offer.dropoff.clone())
        };
        for o in opened.shift.iter_mut().flat_map(|s| &mut s.orders) {
            if o.ended_ms.is_some() {
                o.offer.dropoff.clear();
            } else if o.offer.dropoff.is_empty() {
                let found = kept.get(&o.id).cloned().or_else(|| before(o.id));
                o.offer.dropoff = found.unwrap_or_default();
            }
        }
        // First to the file, then out of the rows.
        self.addresses(opened.shift.as_ref());
        self.db
            .write("UPDATE orders SET dropoff = '' WHERE dropoff <> ''", vec![]);
    }

    fn read_past(&self, last: u64) {
        let past = self.past.clone();
        self.db.read(
            "SELECT s.started_ms, s.ended_ms, s.metres, COALESCE(SUM(o.pay_cents), 0), COUNT(o.id),
                    s.car, s.cost_per_mile
             FROM shifts s LEFT JOIN orders o ON o.shift = s.id AND o.stage = 'delivered'
             WHERE s.id < ?1 GROUP BY s.id ORDER BY s.id",
            vec![id(last)],
            move |found| {
                let tally = |r: &EmbedRow| Tally {
                    started_ms: int(r, 0),
                    ended_ms: r.as_i64(1),
                    metres: real(r, 2),
                    cents: int(r, 3),
                    delivered: int(r, 4) as usize,
                    car: r.as_str(5).map(str::to_owned),
                    cost_per_mile: r.as_f64(6),
                };
                lock(&past).add_shifts(found.rows.iter().map(tally).collect());
            },
        );
        let past = self.past.clone();
        self.db.read(
            "SELECT pickup FROM orders WHERE pickup <> '' GROUP BY pickup ORDER BY MAX(id) DESC LIMIT 500",
            vec![],
            move |found| lock(&past).add_pickups(found.rows.iter().map(|r| text(r, 0)).collect()),
        );
    }

    fn take_over(&self, old: &Old) {
        let mut all: Writes = vec![terms_row(old.terms)];
        for (id, s) in (1..).zip(&old.shifts) {
            all.push(shift_row(&Shift { id, ..s.clone() }));
            all.extend(s.orders.iter().map(|o| order_row(id, o)));
        }
        self.db.write_all(all);
    }

    pub fn shift(&self, s: &Shift) {
        self.db.write_all(vec![shift_row(s)]);
    }

    /// All but the customer's address, which goes to `addresses`.
    pub fn order(&self, shift: u64, o: &Order) {
        self.db.write_all(vec![order_row(shift, o)]);
    }

    /// Keeps those of the orders still open, and no file when there are none.
    pub fn addresses(&self, shift: Option<&Shift>) {
        let open = open_addresses(shift);
        let file = self.dir.join(ADDRESSES);
        self.db.also(move || {
            if !open.is_empty() {
                return write_whole(&file, &serde_json::to_vec(&open)?);
            }
            for left in [&file, &part_of(&file)] {
                if let Err(e) = fs::remove_file(left)
                    && e.kind() != io::ErrorKind::NotFound
                {
                    return Err(e);
                }
            }
            Ok(())
        });
    }

    pub fn terms(&self, t: Terms) {
        self.db.write_all(vec![terms_row(t)]);
    }

    /// The name and which car is in use, not the cars.
    pub fn driver(&self, d: &Driver) {
        self.db.write(
            "INSERT OR REPLACE INTO driver VALUES (1, ?1, ?2)",
            vec![
                EmbedValue::Text(d.name.clone()),
                maybe(d.car.map(|n| n as i64)),
            ],
        );
    }

    pub fn car(&self, c: &Car) {
        self.db.write(
            "INSERT OR REPLACE INTO cars VALUES (?1, ?2, ?3)",
            vec![
                id(c.id),
                EmbedValue::Text(c.name.clone()),
                EmbedValue::Float(c.cost_per_mile),
            ],
        );
    }

    pub fn remove_car(&self, car: u64) {
        self.db
            .write("DELETE FROM cars WHERE id = ?1", vec![id(car)]);
    }

    pub fn note(&self, n: &Note) {
        let spot = |f: fn(Geo) -> f64| n.near.map_or(EmbedValue::Null, |g| EmbedValue::Float(f(g)));
        self.db.write(
            "INSERT OR REPLACE INTO notes VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            vec![
                id(n.id),
                EmbedValue::Text(n.place.clone()),
                EmbedValue::Text(n.words.clone()),
                maybe(n.stops.map(i64::from)),
                spot(|g| g.lat),
                spot(|g| g.lon),
                EmbedValue::Int(n.changed_ms),
            ],
        );
    }

    pub fn remove_note(&self, note: u64) {
        self.db
            .write("DELETE FROM notes WHERE id = ?1", vec![id(note)]);
    }
}

fn terms_row(t: Terms) -> Statement {
    (
        "INSERT OR REPLACE INTO terms VALUES (1, ?1, ?2, ?3)",
        [t.cost_per_mile, t.want_per_mile, t.want_per_hour]
            .map(EmbedValue::Float)
            .into(),
    )
}

fn shift_row(s: &Shift) -> Statement {
    (
        "INSERT OR REPLACE INTO shifts (id, started_ms, ended_ms, metres, car, cost_per_mile)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        vec![
            id(s.id),
            EmbedValue::Int(s.started_ms),
            maybe(s.ended_ms),
            EmbedValue::Float(s.metres),
            s.car.clone().map_or(EmbedValue::Null, EmbedValue::Text),
            s.cost_per_mile.map_or(EmbedValue::Null, EmbedValue::Float),
        ],
    )
}

fn order_row(shift: u64, o: &Order) -> Statement {
    let stage = match o.stage {
        Stage::ToPickup => "topickup",
        Stage::ToDropoff => "todropoff",
        Stage::Delivered => "delivered",
        Stage::Cancelled => "cancelled",
    };
    (
        "INSERT OR REPLACE INTO orders VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8, ?9)",
        vec![
            id(o.id),
            id(shift),
            EmbedValue::Int(o.offer.pay_cents.into()),
            EmbedValue::Float(o.offer.miles),
            EmbedValue::Int(o.offer.minutes.into()),
            EmbedValue::Text(o.offer.pickup.clone()),
            EmbedValue::Text(stage.into()),
            EmbedValue::Int(o.taken_ms),
            maybe(o.ended_ms),
        ],
    )
}

fn open_addresses(shift: Option<&Shift>) -> Addresses {
    shift
        .filter(|s| s.ended_ms.is_none())
        .into_iter()
        .flat_map(|s| &s.orders)
        .filter(|o| o.ended_ms.is_none() && !o.offer.dropoff.is_empty())
        .map(|o| (o.id, o.offer.dropoff.clone()))
        .collect()
}

fn id(n: u64) -> EmbedValue {
    EmbedValue::Int(n as i64)
}

fn maybe(n: Option<i64>) -> EmbedValue {
    n.map_or(EmbedValue::Null, EmbedValue::Int)
}

fn int(r: &EmbedRow, at: usize) -> i64 {
    r.as_i64(at).unwrap_or_default()
}

fn real(r: &EmbedRow, at: usize) -> f64 {
    r.as_f64(at).unwrap_or_default()
}

fn text(r: &EmbedRow, at: usize) -> String {
    r.as_str(at).unwrap_or_default().to_owned()
}

fn order(r: &EmbedRow) -> Order {
    Order {
        id: int(r, 0) as u64,
        offer: Offer {
            pay_cents: int(r, 1) as u32,
            miles: real(r, 2),
            minutes: int(r, 3) as u32,
            pickup: text(r, 4),
            dropoff: text(r, 5),
        },
        stage: match r.as_str(6) {
            Some("topickup") => Stage::ToPickup,
            Some("todropoff") => Stage::ToDropoff,
            Some("delivered") => Stage::Delivered,
            _ => Stage::Cancelled,
        },
        taken_ms: int(r, 7),
        ended_ms: r.as_i64(8),
    }
}

fn note(r: &EmbedRow) -> Note {
    Note {
        id: int(r, 0) as u64,
        place: text(r, 1),
        words: text(r, 2),
        stops: r.as_i64(3).map(|m| m as u16),
        near: r
            .as_f64(4)
            .zip(r.as_f64(5))
            .map(|(lat, lon)| Geo { lat, lon }),
        changed_ms: int(r, 6),
    }
}

fn part_of(file: &Path) -> PathBuf {
    file.with_extension("part")
}

/// The old content or the new, never half of it.
fn write_whole(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let part = part_of(file);
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(&part)?;
    io::Write::write_all(&mut out, bytes)?;
    out.sync_all()?;
    fs::rename(part, file)
}

fn old(dir: &Path) -> io::Result<Option<Old>> {
    let file = dir.join(OLD);
    match fs::read(&file) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(old) => Ok(Some(old)),
            Err(_) => {
                fs::rename(&file, unused(dir, "shifts.unreadable", "json"))?;
                Ok(None)
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// `name.end`, or `name.2.end` and on where that is taken.
fn unused(dir: &Path, name: &str, end: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{end}"));
    let more = (2..).map(|n| dir.join(format!("{name}.{n}.{end}")));
    std::iter::once(first)
        .chain(more)
        .find(|p| !p.exists())
        .expect("endless")
}

/// Kept as a backup, without the customers' addresses an open order still had.
fn retire(dir: &Path, mut old: Old) -> io::Result<()> {
    let backup = unused(dir, "shifts.imported", "json");
    for o in old.shifts.iter_mut().flat_map(|s| &mut s.orders) {
        o.offer.dropoff.clear();
    }
    write_whole(&backup, &serde_json::to_vec(&old)?)?;
    fs::remove_file(dir.join(OLD))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made by the version that used SQLite itself, with an open order.
    fn first_database(file: &Path) {
        let bytes = include_bytes!("../tests/first.db");
        fs::write(file, bytes).unwrap();
    }

    #[test]
    fn the_first_database_is_read_and_its_address_moved_out() {
        let dir = tempfile::tempdir().unwrap();
        first_database(&dir.path().join(FILE));
        for _ in 0..2 {
            let (store, opened) = Store::open(dir.path()).unwrap();
            assert!(store.saved());
            assert_eq!((opened.terms.cost_per_mile, opened.last_order), (0.5, 2));
            let now = opened.shift.unwrap();
            assert_eq!((now.id, now.metres), (2, 5.25));
            assert_eq!(now.orders[0].offer.dropoff, "12 Elm St");
            assert_eq!(opened.notes[0].stops, Some(660));
            assert_eq!(store.past().shifts[0].cents, 743);
            let row = store.rows("SELECT dropoff FROM orders WHERE id = 2", vec![]);
            assert_eq!(text(&row.unwrap()[0], 0), "");
        }
        let part = dir.path().join("open-orders.part");
        fs::write(&part, "12 Elm St").unwrap();
        fs::remove_file(dir.path().join(FILE)).unwrap();
        assert!(Store::open(dir.path()).unwrap().0.saved());
        assert!(!part.exists() && !dir.path().join(ADDRESSES).exists());
    }

    #[test]
    fn the_old_file_is_taken_over_once_and_kept_without_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let order = |id: u64, stage: &str, ended: &str, to: &str| {
            format!(
                r#"{{"id":{id},"offer":{{"pay_cents":743,"miles":5.4,"minutes":22,"pickup":"Tacos","dropoff":"{to}"}},"stage":"{stage}","taken_ms":1,"ended_ms":{ended}}}"#
            )
        };
        let text = format!(
            r#"{{"terms":{{"cost_per_mile":0.5,"want_per_mile":2.0,"want_per_hour":25.0}},"next_id":2,"shifts":[
            {{"started_ms":10,"ended_ms":20,"metres":3218.688,"orders":[{}]}},
            {{"started_ms":30,"ended_ms":null,"metres":5.0,"orders":[{}]}}]}}"#,
            order(1, "delivered", "9", ""),
            order(2, "topickup", "null", "12 Elm St"),
        );
        fs::write(dir.path().join(OLD), text).unwrap();
        for _ in 0..2 {
            let (store, opened) = Store::open(dir.path()).unwrap();
            assert!(store.saved());
            assert_eq!((opened.terms.cost_per_mile, opened.last_order), (0.5, 2));
            let now = opened.shift.unwrap();
            assert_eq!((now.id, now.started_ms, now.ended_ms), (2, 30, None));
            assert_eq!(now.orders[0].offer.dropoff, "12 Elm St");
            let past = store.past();
            assert_eq!(past.shifts.len(), 1);
            assert_eq!((past.shifts[0].cents, past.shifts[0].delivered), (743, 1));
            assert_eq!(past.pickups, ["Tacos"]);
        }
        assert!(!dir.path().join(OLD).exists());
        let backup = fs::read_to_string(dir.path().join("shifts.imported.json")).unwrap();
        assert!(
            backup.contains("Tacos") && !backup.contains("Elm"),
            "{backup}"
        );
    }

    #[test]
    fn no_room_for_a_backup_keeps_nobody_out() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(OLD),
            r#"{"shifts":[{"started_ms":1,"ended_ms":2,"metres":0.0,"orders":[]}]}"#,
        )
        .unwrap();
        let part = dir.path().join("shifts.imported.part");
        fs::create_dir(&part).unwrap();
        for _ in 0..2 {
            assert!(Store::open(dir.path()).unwrap().1.shift.is_some());
        }
        assert!(dir.path().join(OLD).exists());
        fs::remove_dir(&part).unwrap();
        assert!(Store::open(dir.path()).unwrap().1.shift.is_some());
        assert!(!dir.path().join(OLD).exists(), "retired at the next start");
    }

    #[test]
    fn what_was_added_while_the_past_was_read_stays() {
        let tally = |started_ms| Tally {
            started_ms,
            ..Tally::default()
        };
        let mut past = Past {
            shifts: vec![tally(3)],
            pickups: vec!["Tacos".into()],
        };
        past.add_shifts(vec![tally(1), tally(2)]);
        past.add_pickups(vec!["Pizza".into(), "Tacos".into()]);
        assert_eq!(past.shifts, [tally(1), tally(2), tally(3)]);
        assert_eq!(past.pickups, ["Tacos", "Pizza"]);
    }
}
