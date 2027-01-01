//! The characters of an account, in one SQLite file. A save is the page's own
//! JSON, which the zone only keeps: nothing in it is to be trusted.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context;
use kbve_proto::kbve::chuckrpg::v1::ZoneSourceKind;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use serde_json::value::RawValue;

use crate::heaps::{FOREVER, Found, GRACE_MS, Heap, Loose, STAYS, Shift};
use crate::sheet::{Filling, Sheet};
use crate::sources::{BLOWS, Counts, Filed, Own, Renewal, Source, Take};
use crate::things::{How, Lies, Shelved, Spot};

/// As `SLOTS` in src/save.ts.
pub const SLOTS: u8 = 3;
/// How many settled trades a save may name.
const SETTLED: usize = 64;
/// Largest save taken, in bytes.
pub const MAX_SAVE: usize = 2 << 20;
/// How many saves before its last a slot keeps, to be got back by hand, and how
/// far apart, as a game is saved twice a minute. One that is erased is always kept.
const BEFORE: i64 = 5;
const APART_MS: i64 = 3_600_000;
/// How many days' copies are kept, and how often it is looked whether today's is made.
const DAYS: usize = 14;
const LEFT: Duration = Duration::from_secs(86_400);
const LOOKS: Duration = Duration::from_secs(1800);
/// The copies that are made before the file is of a shape no release before knows. They stay.
const BEFORE_2: &str = "saves-before-2.sqlite";
const BEFORE_3: &str = "saves-before-3.sqlite";
const BEFORE_4: &str = "saves-before-4.sqlite";
const BEFORE_5: &str = "saves-before-5.sqlite";
/// The table shape, as `PRAGMA user_version`.
const SHAPE: i32 = 5;
/// How long after an account's first guest came along the rest of them may.
const ADOPTS_MS: i64 = 86_400_000;
/// How long a character that was played before its first save waits for that.
const UNBORN_MS: i64 = 60_000;

/// What is in a slot; an emptied one has a revision still, and no save.
#[derive(Debug, serde::Serialize)]
pub struct Kept {
    pub slot: u8,
    pub revision: i64,
    pub save: Option<Box<RawValue>>,
    pub sheet: Option<Sheet>,
    /// When the sheet last changed; one made from a save is as old as that.
    pub sheet_ms: Option<i64>,
    /// Whether the sheet is only what the save comes to, and goes on doing so until a page plays it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    #[serde(skip)]
    pub holder: Option<String>,
}

/// What becomes of a slot.
#[derive(Clone, Copy)]
pub enum Does<'a> {
    Save(&'a str),
    /// The save of a guest's character, which may come along.
    Adopt(&'a str),
    Empty,
}

pub struct Loaded {
    pub sheet: Sheet,
    pub sheet_ms: i64,
    /// Whether its slot has no save yet.
    pub unborn: bool,
    /// When it was made, 0 where nobody knows, and below 0 for one who came along with a guest then.
    pub made_ms: i64,
    pub own: Own,
    /// What its save says of the bags, where its sheet does not yet.
    pub filling: Option<Filling>,
    pub said: Said,
}

/// A page and one of its deeds.
pub type Told = (u32, u32);

/// A sheet to be written, if `hold` still has it.
pub struct Write {
    pub account: String,
    pub slot: u8,
    pub hold: String,
    pub sheet: Sheet,
    /// What it had from sources since it was last written, and did to the houses.
    pub takes: Vec<Take>,
    pub shelved: Vec<Shelved>,
    /// And to the ground, in that order.
    pub shifts: Vec<Shift>,
}

/// What became of a `Write`.
#[derive(Debug, PartialEq)]
pub enum Wrote {
    Done,
    /// Another has it, or it was erased.
    Lost,
    /// Not done: another zone had something of these first, which are as they are here.
    Short(Vec<Filed>, Vec<Spot>, Vec<Found>),
    /// Not done, as another of those it was to be written together with could not be.
    Parted,
    /// Not done, as the file takes something of these from nobody. It says so each time it is tried.
    Failed,
}

#[derive(Debug, PartialEq)]
pub enum Put {
    /// Done, at this revision.
    At(i64),
    /// The same, for the first save of a character, with its sheet if it came along with a guest.
    Born(i64, Option<Box<Sheet>>),
    /// Not done: the slot is at this one, and not where the page thought.
    Behind(i64),
}

/// The file, and how many times it had been opened by a zone before.
#[derive(Clone)]
pub struct Saves(Arc<Mutex<Connection>>, u32);

impl Saves {
    /// A file from before there were sheets is copied beside itself first.
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::open_with(path, None)
    }

    /// The same, but it is copied into `copies`.
    pub fn open_with(path: &Path, copies: Option<&Path>) -> anyhow::Result<Self> {
        let into = copies.or(path.parent()).unwrap_or(Path::new("."));
        Self::on(Connection::open(path)?, into)
    }

    fn on(mut db: Connection, copies: &Path) -> anyhow::Result<Self> {
        // While one release gives way to the next, both have the file open.
        db.busy_timeout(Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        let path = db.path().map(PathBuf::from).unwrap_or_default();
        let made = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let shape: i32 = made.pragma_query_value(None, "user_version", |r| r.get(0))?;
        anyhow::ensure!(
            shape <= SHAPE,
            "the saves are shape {shape}, this zone knows {SHAPE}"
        );
        if shape == 0 {
            made.execute_batch(
                "CREATE TABLE character (
                    account TEXT NOT NULL,
                    slot INTEGER NOT NULL,
                    revision INTEGER NOT NULL,
                    written_ms INTEGER NOT NULL,
                    save TEXT,
                    PRIMARY KEY (account, slot)
                ) STRICT;
                CREATE TABLE character_before (
                    account TEXT NOT NULL,
                    slot INTEGER NOT NULL,
                    revision INTEGER NOT NULL,
                    written_ms INTEGER NOT NULL,
                    save TEXT NOT NULL,
                    PRIMARY KEY (account, slot, revision)
                ) STRICT;",
            )?;
        }
        let before = match shape {
            1 => Some(BEFORE_2),
            2 => Some(BEFORE_3),
            3 => Some(BEFORE_4),
            4 => Some(BEFORE_5),
            _ => None,
        };
        if let Some(name) = before {
            let done = copies.join(name);
            // Nobody else writes meanwhile, as `made` has begun. One that is there is of a start that failed.
            copied(&path, &done).with_context(|| {
                format!(
                    "the saves are left as they were, at shape {shape}: they could not first be copied to {}",
                    done.display()
                )
            })?;
        }
        if shape < 2 {
            made.execute_batch(
                "ALTER TABLE character ADD COLUMN sheet TEXT;
                ALTER TABLE character ADD COLUMN sheet_ms INTEGER NOT NULL DEFAULT 0;
                ALTER TABLE character ADD COLUMN holder TEXT;
                ALTER TABLE character_before ADD COLUMN sheet TEXT;
                CREATE TABLE adoption (
                    account TEXT NOT NULL PRIMARY KEY,
                    first_ms INTEGER NOT NULL
                ) STRICT;",
            )?;
        }
        if shape < 3 {
            // A shared source is nobody's: its account is empty.
            made.execute_batch(
                "ALTER TABLE character ADD COLUMN made_ms INTEGER NOT NULL DEFAULT 0;
                CREATE TABLE taken (
                    account TEXT NOT NULL,
                    slot INTEGER NOT NULL,
                    kind INTEGER NOT NULL,
                    id TEXT NOT NULL,
                    what TEXT NOT NULL,
                    count INTEGER NOT NULL,
                    full_ms INTEGER NOT NULL,
                    PRIMARY KEY (account, slot, kind, id, what)
                ) STRICT, WITHOUT ROWID;
                CREATE INDEX taken_full ON taken (full_ms);",
            )?;
        }
        if shape < 4 {
            // Where nothing was put, what was laid out is gone. The zone of the release before
            // leaves the bags out of the sheets it writes, and they are not to be filled again.
            made.execute_batch(
                "CREATE TABLE shelf (
                    house TEXT NOT NULL,
                    id INTEGER NOT NULL,
                    item TEXT,
                    kept INTEGER NOT NULL,
                    full_ms INTEGER NOT NULL,
                    PRIMARY KEY (house, id)
                ) STRICT, WITHOUT ROWID;
                CREATE TRIGGER bags_stay AFTER UPDATE OF sheet ON character
                WHEN json_type(OLD.sheet, '$.bags') IS NOT NULL
                    AND NEW.sheet IS NOT NULL AND json_type(NEW.sheet, '$.bags') IS NULL
                BEGIN
                    UPDATE character
                    SET sheet = json_set(NEW.sheet, '$.bags', json_extract(OLD.sheet, '$.bags'))
                    WHERE account = NEW.account AND slot = NEW.slot;
                END;",
            )?;
        }
        if shape < 5 {
            made.execute_batch(
                "CREATE TABLE heap (
                    id INTEGER PRIMARY KEY,
                    account TEXT NOT NULL,
                    slot INTEGER NOT NULL,
                    page INTEGER NOT NULL,
                    seq INTEGER NOT NULL,
                    x REAL NOT NULL,
                    y REAL NOT NULL,
                    z REAL NOT NULL,
                    below INTEGER NOT NULL,
                    until_ms INTEGER NOT NULL,
                    young INTEGER NOT NULL
                ) STRICT;
                CREATE INDEX heap_until ON heap (until_ms);
                CREATE TABLE loose (
                    heap INTEGER NOT NULL,
                    number INTEGER NOT NULL,
                    item TEXT NOT NULL,
                    count INTEGER NOT NULL,
                    wear INTEGER NOT NULL,
                    tier INTEGER NOT NULL,
                    of_ref TEXT,
                    print INTEGER,
                    sigil TEXT,
                    PRIMARY KEY (heap, number)
                ) STRICT, WITHOUT ROWID;
                CREATE TABLE turn (n INTEGER NOT NULL) STRICT;
                INSERT INTO turn VALUES (0);",
            )?;
            made.pragma_update(None, "user_version", SHAPE)?;
        }
        let turn = made.query_row("UPDATE turn SET n = n + 1 RETURNING n", [], |r| r.get(0))?;
        made.commit()?;
        Ok(Self(Arc::new(Mutex::new(db)), turn))
    }

    /// Copies the whole file into `into`, once a day, and lets the oldest go.
    /// Returns when the newest was made.
    pub fn copy(&self, into: &Path) -> anyhow::Result<SystemTime> {
        let (day, from): (String, _) = {
            let db = self.db();
            let day = db.query_row("SELECT date('now')", [], |r| r.get(0))?;
            (day, db.path().map(PathBuf::from).unwrap_or_default())
        };
        let done = into.join(format!("saves-{day}.sqlite"));
        if !done.try_exists()? {
            copied(&from, &done)?;
        }
        let named = |p: &Path, begins: &str| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let rest = name.strip_prefix(begins).map(str::to_owned);
            rest.filter(|r| r.ends_with(".sqlite"))
        };
        let mut all = Vec::new();
        for file in std::fs::read_dir(into)? {
            let path = file?.path();
            if named(&path, "saves-").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
                all.push(path);
            } else if named(&path, "part-").is_some()
                && let Ok(made) = path.metadata().and_then(|m| m.modified())
                && made.elapsed().is_ok_and(|e| e > LEFT)
            {
                // Of a zone that ended while it copied.
                _ = std::fs::remove_file(path);
            }
        }
        all.sort();
        for old in all.iter().rev().skip(DAYS) {
            std::fs::remove_file(old)?;
        }
        Ok(done.metadata()?.modified()?)
    }

    /// Goes on copying for as long as the zone runs, and tells `made` when, in seconds.
    pub async fn copies(self, into: PathBuf, made: Arc<AtomicU64>) {
        loop {
            let (saves, dir) = (self.clone(), into.clone());
            match tokio::task::spawn_blocking(move || saves.copy(&dir)).await {
                Ok(Ok(at)) => {
                    let at = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    made.store(at, Relaxed);
                }
                Ok(Err(e)) => tracing::error!("the saves could not be copied: {e:#}"),
                Err(e) => tracing::error!("the copying of saves ended: {e}"),
            }
            tokio::time::sleep(LOOKS).await;
        }
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn all(&self, account: &str) -> anyhow::Result<Vec<Kept>> {
        let db = self.db();
        let mut each = db.prepare_cached(
            "SELECT slot, revision, save, sheet, iif(sheet IS NULL, written_ms, sheet_ms), holder
             FROM character WHERE account = ?1 AND revision > 0 ORDER BY slot",
        )?;
        let mut rows = each.query([account])?;
        let mut all = Vec::new();
        while let Some(r) = rows.next()? {
            let save: Option<String> = r.get(2)?;
            let sheet: Option<String> = r.get(3)?;
            let fresh = save.is_some() && sheet.is_none();
            let sheet = match (&save, sheet) {
                (None, _) => None,
                (Some(save), None) => Some(of_save(save)?),
                (Some(save), Some(sheet)) => Some(saved(serde_json::from_str(&sheet)?, save).0),
            };
            all.push(Kept {
                slot: r.get(0)?,
                revision: r.get(1)?,
                save: save.map(RawValue::from_string).transpose()?,
                sheet_ms: sheet.is_some().then(|| r.get(4)).transpose()?,
                sheet,
                fresh,
                holder: r.get(5)?,
            });
        }
        Ok(all)
    }

    /// Where a slot is, 0 for one never used.
    pub fn revision(&self, account: &str, slot: u8) -> anyhow::Result<i64> {
        let at = self.db().query_row(
            "SELECT revision FROM character WHERE account = ?1 AND slot = ?2",
            params![account, slot],
            |r| r.get(0),
        );
        Ok(at.optional()?.unwrap_or(0))
    }

    /// Puts a save in a slot that is still at `revision`, 0 being one never
    /// used, or empties it. What was there is kept aside.
    pub fn put(
        &self,
        account: &str,
        slot: u8,
        revision: i64,
        does: Does<'_>,
    ) -> anyhow::Result<Put> {
        let now = now_ms();
        let save = match does {
            Does::Save(save) | Does::Adopt(save) => Some(save),
            Does::Empty => None,
        };
        let mut db = self.db();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (at, had, waits): (i64, bool, bool) = tx
            .query_row(
                "SELECT revision, save IS NOT NULL, sheet IS NOT NULL AND sheet_ms > ?3
                 FROM character WHERE account = ?1 AND slot = ?2",
                params![account, slot, now - UNBORN_MS],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?
            .unwrap_or_default();
        if at != revision {
            return Ok(Put::Behind(at));
        }
        let born = save.is_some() && !had;
        let adopted = match does {
            Does::Adopt(save) if at == 0 && adopts(&tx, account, now)? => Some(of_save(save)?),
            _ => None,
        };
        tx.execute(
            "INSERT INTO character_before (account, slot, revision, written_ms, save, sheet)
             SELECT account, slot, revision, written_ms, save, sheet FROM character
             WHERE account = ?1 AND slot = ?2 AND save IS NOT NULL AND (?3 OR NOT EXISTS (
                SELECT 1 FROM character_before
                WHERE account = ?1 AND slot = ?2 AND written_ms > ?4))",
            params![account, slot, save.is_none(), now - APART_MS],
        )?;
        tx.execute(
            "DELETE FROM character_before WHERE account = ?1 AND slot = ?2 AND revision NOT IN (
                SELECT revision FROM character_before WHERE account = ?1 AND slot = ?2
                ORDER BY revision DESC LIMIT ?3)",
            params![account, slot, BEFORE],
        )?;
        tx.execute(
            "INSERT INTO character (account, slot, revision, written_ms, save) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (account, slot) DO UPDATE SET revision = excluded.revision,
                written_ms = excluded.written_ms, save = excluded.save",
            params![account, slot, at + 1, now, save],
        )?;
        if save.is_none() {
            tx.execute(
                "UPDATE character SET sheet = NULL, sheet_ms = 0, holder = NULL, made_ms = 0
                 WHERE account = ?1 AND slot = ?2",
                params![account, slot],
            )?;
            let had = "DELETE FROM taken WHERE account = ?1 AND slot = ?2";
            tx.execute(had, params![account, slot])?;
        } else if born && (adopted.is_some() || !waits) {
            // With a save and no sheet, it has what the save comes to until it is played.
            let sheet = adopted.is_none().then(Sheet::starter);
            let sheet = sheet.map(|s| serde_json::to_string(&s)).transpose()?;
            let made = if adopted.is_some() { -now } else { now };
            tx.execute(
                "UPDATE character SET sheet = ?3, sheet_ms = ?4, made_ms = ?5
                 WHERE account = ?1 AND slot = ?2",
                params![account, slot, sheet, now, made],
            )?;
        }
        tx.commit()?;
        Ok(if born {
            Put::Born(at + 1, adopted.map(Box::new))
        } else {
            Put::At(at + 1)
        })
    }

    /// The sheet of a character `page` is to play, which `hold` has from here
    /// on. One that is played before its first save has a row without one.
    pub fn load(&self, account: &str, slot: u8, hold: &str, page: u32) -> anyhow::Result<Loaded> {
        let now = now_ms();
        let mut db = self.db();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        type Row = (Option<String>, Option<String>, i64, i64, i64);
        let row: Option<Row> = tx
            .query_row(
                "SELECT save, sheet, sheet_ms, written_ms, made_ms FROM character
                 WHERE account = ?1 AND slot = ?2",
                params![account, slot],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let (save, sheet, at, written, made) = row.unwrap_or_default();
        let sheet: Option<Sheet> = sheet.map(|s| serde_json::from_str(&s)).transpose()?;
        let unborn = save.is_none();
        let old = sheet.as_ref().is_some_and(|s| s.bags.is_none());
        let filling = old.then(|| serde_json::from_str(save.as_deref().unwrap_or("null")));
        let filling = filling.transpose()?.map(|save| Filling::of(&save));
        let text = save.clone().unwrap_or_default();
        let (sheet, sheet_ms, made_ms) = match (sheet, save) {
            // Without a save, only the page that played it is known to mean the same one.
            (Some(sheet), save) if save.is_some() || sheet.knows(page) => (sheet, at, made),
            (_, Some(save)) => (of_save(&save)?, written, made),
            (_, None) => {
                let had = "DELETE FROM taken WHERE account = ?1 AND slot = ?2";
                tx.execute(had, params![account, slot])?;
                (Sheet::starter(), now, now)
            }
        };
        let (sheet, said) = saved(sheet, &text);
        let mut own = Own::default();
        for (source, counts, full_ms) in filed(&tx, (account, slot), None, now)? {
            for (what, count) in counts {
                own.had(source.clone(), what, count, full_ms);
            }
        }
        tx.execute(
            "INSERT INTO character
                (account, slot, revision, written_ms, sheet, sheet_ms, holder, made_ms)
             VALUES (?1, ?2, 0, ?5, ?3, ?4, ?6, ?7)
             ON CONFLICT (account, slot) DO UPDATE SET sheet = excluded.sheet,
                sheet_ms = excluded.sheet_ms, holder = excluded.holder, made_ms = excluded.made_ms",
            params![
                account,
                slot,
                serde_json::to_string(&sheet)?,
                sheet_ms,
                now,
                hold,
                made_ms
            ],
        )?;
        tx.commit()?;
        Ok(Loaded {
            sheet,
            sheet_ms,
            unborn,
            made_ms,
            own,
            filling,
            said,
        })
    }

    /// What is gone from the shared sources.
    pub fn shared(&self) -> anyhow::Result<Vec<Filed>> {
        filed(&self.db(), NOBODY, None, now_ms())
    }

    /// How the houses are that are not as they were laid out.
    pub fn shelves(&self) -> anyhow::Result<Vec<Spot>> {
        let db = self.db();
        let mut each = db.prepare("SELECT house, id FROM shelf WHERE full_ms > ?1")?;
        let all = each.query_map([now_ms()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let all: Vec<(String, u32)> = all.collect::<Result<_, _>>()?;
        all.into_iter().map(|(h, id)| spot(&db, h, id)).collect()
    }

    /// Which of the zones that had this file open this is.
    pub fn turn(&self) -> u32 {
        self.1
    }

    /// All that lies on the ground, if another zone wrote anything since it was `at` that, and where it is now.
    pub fn heaps(&self, at: Option<i64>) -> anyhow::Result<Option<(i64, Vec<Heap>)>> {
        let mut db = self.db();
        let tx = db.transaction()?;
        // Only what others write changes it.
        let is: i64 = tx.pragma_query_value(None, "data_version", |r| r.get(0))?;
        if at == Some(is) {
            return Ok(None);
        }
        Ok(Some((is, heaps(&tx, None, now_ms() - GRACE_MS)?)))
    }

    /// Writes what guests did to the houses, and says how those are where another zone was first.
    pub fn asides(&self, all: &[Shelved], ms: i64) -> anyhow::Result<Vec<Spot>> {
        let mut db = self.db();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(FULL_SHELVES, [ms])?;
        let mut short = Vec::new();
        for one in all {
            if !shelves(&tx, one)? {
                short.extend(spots(&tx, std::slice::from_ref(one))?);
            }
        }
        tx.commit()?;
        Ok(short)
    }

    pub fn holds(&self, account: &str, slot: u8, hold: &str) -> anyhow::Result<bool> {
        let held = self.db().query_row(
            "SELECT EXISTS (SELECT 1 FROM character WHERE account = ?1 AND slot = ?2 AND holder = ?3)",
            params![account, slot, hold],
            |r| r.get(0),
        )?;
        Ok(held)
    }

    /// Writes all at once, each group of sheets as `write_together` does, and says what became of
    /// them. `renewals` are full later than they were.
    pub fn write(
        &self,
        all: &[Vec<Write>],
        renewals: &[Renewal],
        ms: i64,
    ) -> anyhow::Result<Vec<Vec<Wrote>>> {
        let wired = |of: &Vec<Write>| of.iter().map(|w| serde_json::to_string(&w.sheet)).collect();
        let sheets: Vec<Vec<String>> = all.iter().map(wired).collect::<Result<_, _>>()?;
        let mut db = self.db();
        let mut tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for Renewal {
            source,
            full_ms,
            blows,
        } in renewals
        {
            // Only of what something is gone from.
            tx.prepare_cached(
                "INSERT INTO taken (account, slot, kind, id, what, count, full_ms)
                 SELECT '', 0, ?1, ?2, ?3, ?4, max(full_ms) FROM taken
                 WHERE account = '' AND slot = 0 AND kind = ?1 AND id = ?2
                 GROUP BY kind, id HAVING ?4 > 0
                 ON CONFLICT DO UPDATE SET count = max(count, excluded.count)",
            )?
            .execute(params![source.kind as i32, source.id, BLOWS, blows])?;
            tx.prepare_cached(
                "UPDATE taken SET full_ms = max(full_ms, ?3)
                 WHERE account = '' AND slot = 0 AND kind = ?1 AND id = ?2",
            )?
            .execute(params![source.kind as i32, source.id, full_ms])?;
        }
        // What is full again, or is of no more use to know.
        tx.execute("DELETE FROM taken WHERE full_ms <= ?1", [ms])?;
        tx.execute(FULL_SHELVES, [ms])?;
        let past = ms - GRACE_MS;
        clears(&tx, past)?;
        let mut wrote = Vec::with_capacity(all.len());
        for (group, sheets) in all.iter().zip(&sheets) {
            wrote.push(write_together(&mut tx, group, sheets, ms)?);
        }
        tx.commit()?;
        Ok(wrote)
    }
}

/// Writes several sheets, as `sheets` has them, in one savepoint, each with what it had from sources
/// and did to the houses and the ground: all of them, or none if one is not held or falls short.
fn write_together(
    tx: &mut Transaction<'_>,
    all: &[Write],
    sheets: &[String],
    ms: i64,
) -> anyhow::Result<Vec<Wrote>> {
    let one = tx.savepoint()?;
    let mut wrote = Vec::with_capacity(all.len());
    for (w, sheet) in all.iter().zip(sheets) {
        wrote.push(match written(&one, w, sheet, ms) {
            Err(e) if breaks(&e) => {
                tracing::error!("{} could not be written, unlike the rest: {e:#}", w.hold);
                Wrote::Failed
            }
            wrote => wrote?,
        });
    }
    if wrote.iter().all(|w| *w == Wrote::Done) {
        one.commit()?;
        return Ok(wrote);
    }
    drop(one);
    for (w, wrote) in all.iter().zip(&mut wrote) {
        match wrote {
            Wrote::Done => *wrote = Wrote::Parted,
            Wrote::Short(filed, houses, found) => {
                *filed = shorts(tx, w, ms)?;
                *houses = spots(tx, &w.shelved)?;
                *found = finds(tx, &w.shifts)?;
            }
            _ => {}
        }
    }
    Ok(wrote)
}

/// Whether it is what was written that the file does not take, and not the file that is at fault.
fn breaks(e: &anyhow::Error) -> bool {
    let code = e
        .downcast_ref()
        .and_then(rusqlite::Error::sqlite_error_code);
    code == Some(rusqlite::ErrorCode::ConstraintViolation)
}

/// Writes one sheet and all that goes with it, which is to be undone if it is not `Done`. What it is `Short` of is not said yet.
fn written(db: &Connection, w: &Write, sheet: &str, ms: i64) -> anyhow::Result<Wrote> {
    let rows = db
        .prepare_cached(
            "UPDATE character SET sheet = ?4, sheet_ms = ?5
             WHERE account = ?1 AND slot = ?2 AND holder = ?3",
        )?
        .execute(params![w.account, w.slot, w.hold, sheet, ms])?;
    if rows == 0 {
        return Ok(Wrote::Lost);
    }
    let mut fits = true;
    for take in &w.takes {
        fits = fits && takes(db, w, take)?;
    }
    for shelved in &w.shelved {
        fits = fits && shelves(db, shelved)?;
    }
    for shift in &w.shifts {
        fits = fits && shifts(db, shift)?;
    }
    Ok(if fits {
        Wrote::Done
    } else {
        Wrote::Short(Vec::new(), Vec::new(), Vec::new())
    })
}

/// How the shared sources are that it had something from.
fn shorts(db: &Connection, w: &Write, ms: i64) -> anyhow::Result<Vec<Filed>> {
    let shared: BTreeSet<_> = (w.takes.iter())
        .map(|t| &t.source)
        .filter(|s| s.shared())
        .collect();
    let is = |source: &Source| {
        let is = filed(db, NOBODY, Some(source), ms)?.pop();
        Ok(is.unwrap_or_else(|| (source.clone(), Counts::new(), ms)))
    };
    shared.into_iter().map(is).collect()
}

/// Whose the shared sources are in the file.
const NOBODY: (&str, u8) = ("", 0);

/// Writes what a character had of a source, unless that is shared and has not as much any more.
fn takes(db: &Connection, w: &Write, t: &Take) -> anyhow::Result<bool> {
    let (account, slot) = if t.source.shared() {
        NOBODY
    } else {
        (w.account.as_str(), w.slot)
    };
    let how = if t.source.shared() {
        "INSERT INTO taken (account, slot, kind, id, what, count, full_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT DO UPDATE SET count = count + excluded.count,
            full_ms = max(full_ms, excluded.full_ms)
         WHERE count + excluded.count <= ?8"
    } else {
        "INSERT INTO taken (account, slot, kind, id, what, count, full_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT DO UPDATE SET count = excluded.count, full_ms = excluded.full_ms
         WHERE ?8 > 0"
    };
    let kind = t.source.kind as i32;
    let rows = db.prepare_cached(how)?.execute(params![
        account,
        slot,
        kind,
        t.source.id,
        t.what,
        t.count,
        t.full_ms,
        t.most
    ])?;
    if t.source.shared() {
        // All of it is full again at once.
        db.prepare_cached(
            "UPDATE taken SET full_ms = max(full_ms, ?3)
             WHERE account = '' AND slot = 0 AND kind = ?1 AND id = ?2",
        )?
        .execute(params![kind, t.source.id, t.full_ms])?;
    }
    Ok(rows > 0)
}

const FULL_SHELVES: &str = "DELETE FROM shelf WHERE full_ms <= ?1";

/// Writes what was done to a house, unless that cannot be any more.
fn shelves(db: &Connection, s: &Shelved) -> anyhow::Result<bool> {
    let rows = match &s.how {
        How::Takes => db
            .prepare_cached(
                "INSERT INTO shelf (house, id, item, kept, full_ms) VALUES (?1, ?2, NULL, 0, ?3)
                 ON CONFLICT DO NOTHING",
            )?
            .execute(params![s.house, s.id, s.until_ms])?,
        How::Lifts { item, kept } => db
            .prepare_cached(
                "DELETE FROM shelf WHERE house = ?1 AND id = ?2 AND item = ?3 AND kept = ?4",
            )?
            .execute(params![s.house, s.id, item, kept])?,
        How::Puts { into, item, kept } => db
            .prepare_cached(
                "INSERT INTO shelf (house, id, item, kept, full_ms)
                 SELECT ?1, ?2, ?3, ?4, ?5
                 WHERE NOT EXISTS (SELECT 1 FROM shelf WHERE house = ?1 AND id = ?6)
                 ON CONFLICT DO NOTHING",
            )?
            .execute(params![s.house, s.id, item, kept, s.until_ms, into])?,
    };
    Ok(rows > 0)
}

fn spot(db: &Connection, house: String, id: u32) -> anyhow::Result<Spot> {
    let is = db
        .prepare_cached("SELECT item, kept, full_ms FROM shelf WHERE house = ?1 AND id = ?2")?
        .query_row(params![house, id], |r| {
            Ok(Lies {
                item: r.get(0)?,
                kept: r.get(1)?,
                until_ms: r.get(2)?,
            })
        })
        .optional()?;
    Ok((house, id, is))
}

/// How all is that these had to do with.
fn spots(db: &Connection, all: &[Shelved]) -> anyhow::Result<Vec<Spot>> {
    let every = all.iter().flat_map(|s| {
        let into = match s.how {
            How::Puts { into, .. } => Some(into),
            _ => None,
        };
        [Some(s.id), into]
            .into_iter()
            .flatten()
            .map(|id| (s.house.as_str(), id))
    });
    let every: BTreeSet<_> = every.collect();
    (every.into_iter())
        .map(|(house, id)| spot(db, house.into(), id))
        .collect()
}

/// As `Heaps::clears` has it of all that lay there too long, one after the other.
fn clears(db: &Connection, past: i64) -> anyhow::Result<()> {
    let [deed, ring] = STAYS;
    db.prepare_cached(
        "DELETE FROM loose WHERE item NOT IN (?2, ?3)
         AND heap IN (SELECT id FROM heap WHERE until_ms <= ?1)",
    )?
    .execute(params![past, deed, ring])?;
    db.prepare_cached(
        "DELETE FROM heap WHERE until_ms <= ?1
         AND NOT EXISTS (SELECT 1 FROM loose WHERE heap = id)",
    )?
    .execute([past])?;
    db.prepare_cached("UPDATE heap SET until_ms = ?2 WHERE until_ms <= ?1")?
        .execute([past, FOREVER])?;
    Ok(())
}

/// Writes what was done to the ground, unless there is not as much there any more.
fn shifts(db: &Connection, shift: &Shift) -> anyhow::Result<bool> {
    let erases = |heap: u64| {
        db.prepare_cached("DELETE FROM loose WHERE heap = ?1")?
            .execute([heap as i64])?;
        db.prepare_cached("DELETE FROM heap WHERE id = ?1")?
            .execute([heap as i64])
    };
    match *shift {
        Shift::Lays(ref h) => {
            let id = h.id as i64;
            let [x, y, z] = h.at;
            db.prepare_cached(
                "INSERT INTO heap (id, account, slot, page, seq, x, y, z, below, until_ms, young)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )?
            .execute(params![
                id, h.whose.0, h.whose.1, h.page, h.seq, x, y, z, h.below, h.until_ms, h.young
            ])?;
            let mut each = db.prepare_cached(
                "INSERT INTO loose (heap, number, item, count, wear, tier, of_ref, print, sigil)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for (number, l) in &h.items {
                each.execute(params![
                    id, number, l.item, l.count, l.wear, l.tier, l.of, l.print, l.sigil
                ])?;
            }
        }
        Shift::Takes {
            heap,
            number,
            count,
        } => {
            let rows = db
                .prepare_cached(
                    "UPDATE loose SET count = count - ?3
                     WHERE heap = ?1 AND number = ?2 AND count >= ?3",
                )?
                .execute(params![heap as i64, number, count])?;
            if rows == 0 {
                return Ok(false);
            }
            db.prepare_cached("DELETE FROM loose WHERE heap = ?1 AND number = ?2 AND count = 0")?
                .execute(params![heap as i64, number])?;
            let left = "SELECT EXISTS (SELECT 1 FROM loose WHERE heap = ?1)";
            let left: bool = db
                .prepare_cached(left)?
                .query_row([heap as i64], |r| r.get(0))?;
            if !left {
                erases(heap)?;
            }
        }
        Shift::Goes {
            heap,
            from_ms: Some(ms),
        } => {
            db.prepare_cached("UPDATE heap SET until_ms = min(until_ms, ?2) WHERE id = ?1")?
                .execute(params![heap as i64, ms])?;
        }
        Shift::Goes { heap, .. } => _ = erases(heap)?,
    }
    Ok(true)
}

/// How those heaps are that these took from.
fn finds(db: &Connection, all: &[Shift]) -> anyhow::Result<Vec<Found>> {
    let every = all.iter().filter_map(|s| match s {
        Shift::Takes { heap, .. } => Some(*heap),
        _ => None,
    });
    let every: BTreeSet<_> = every.collect();
    (every.into_iter())
        .map(|id| Ok((id, heaps(db, Some(id), 0)?.pop())))
        .collect()
}

/// All that lies on the ground after `now`, or that one heap.
fn heaps(db: &Connection, only: Option<u64>, now: i64) -> anyhow::Result<Vec<Heap>> {
    let mut each = db.prepare_cached(
        "SELECT id, account, slot, page, seq, x, y, z, below, until_ms,
            number, item, count, wear, tier, of_ref, print, sigil, young
         FROM heap JOIN loose ON heap = id
         WHERE (until_ms > ?1 OR item IN (?3, ?4)) AND (?2 IS NULL OR id = ?2)
         ORDER BY id, number",
    )?;
    let [deed, ring] = STAYS;
    let mut rows = each.query(params![now, only.map(|id| id as i64), deed, ring])?;
    let mut all: Vec<Heap> = Vec::new();
    while let Some(r) = rows.next()? {
        let id = r.get::<_, i64>(0)? as u64;
        if all.last().is_none_or(|h| h.id != id) {
            all.push(Heap {
                id,
                whose: (r.get(1)?, r.get(2)?),
                page: r.get(3)?,
                seq: r.get(4)?,
                at: [r.get(5)?, r.get(6)?, r.get(7)?],
                below: r.get(8)?,
                until_ms: r.get(9)?,
                young: r.get(18)?,
                items: BTreeMap::new(),
            });
        }
        let loose = Loose {
            item: r.get(11)?,
            count: r.get(12)?,
            wear: r.get(13)?,
            tier: r.get(14)?,
            of: r.get(15)?,
            print: r.get(16)?,
            sigil: r.get(17)?,
        };
        if let Some(heap) = all.last_mut() {
            heap.items.insert(r.get(10)?, loose);
        }
    }
    Ok(all)
}

/// What is gone from the sources of one, or from that one of them, for as long as they are not full again.
fn filed(
    db: &Connection,
    (account, slot): (&str, u8),
    only: Option<&Source>,
    now: i64,
) -> anyhow::Result<Vec<Filed>> {
    let mut each = db.prepare_cached(
        "SELECT kind, id, what, count, full_ms FROM taken
         WHERE account = ?1 AND slot = ?2 AND full_ms > ?3
            AND (?4 IS NULL OR (kind = ?4 AND id = ?5)) ORDER BY kind, id",
    )?;
    let kind = only.map(|s| s.kind as i32);
    let id = only.map(|s| s.id.as_str());
    let mut rows = each.query(params![account, slot, now, kind, id])?;
    let mut all: Vec<Filed> = Vec::new();
    while let Some(r) = rows.next()? {
        // One of a kind that this release does not know is left alone.
        let Ok(kind) = ZoneSourceKind::try_from(r.get::<_, i32>(0)?) else {
            continue;
        };
        let source = Source {
            kind,
            id: r.get(1)?,
        };
        if all.last().is_none_or(|l| l.0 != source) {
            all.push((source, Counts::new(), 0));
        }
        if let Some((_, counts, full_ms)) = all.last_mut() {
            counts.insert(r.get(2)?, r.get(3)?);
            *full_ms = r.get::<_, i64>(4)?.max(*full_ms);
        }
    }
    Ok(all)
}

/// Copies the whole file `from` to `done`, if that is not there, on a connection of its own.
fn copied(from: &Path, done: &Path) -> anyhow::Result<()> {
    // Under another name until it is whole, and one no other zone has.
    let part = done.with_file_name(format!("part-{:016x}.sqlite", drawn()));
    let made = || -> anyhow::Result<()> {
        let only = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(from, only)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute("VACUUM INTO ?1", [part.to_string_lossy()])?;
        let copy = Connection::open_with_flags(&part, only)?;
        let sound: String = copy.pragma_query_value(None, "integrity_check", |r| r.get(0))?;
        anyhow::ensure!(sound == "ok", "the copy is not sound: {sound}");
        copy.query_row("SELECT count(*) FROM character", [], |r| r.get::<_, i64>(0))
            .context("the copy has no table of characters")?;
        drop(copy);
        std::fs::File::open(&part)?.sync_all()?;
        std::fs::rename(&part, done)?;
        if let Some(into) = done.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::File::open(into)?.sync_all()?;
        }
        Ok(())
    }();
    if made.is_err() {
        _ = std::fs::remove_file(&part);
    } else {
        tracing::info!("the saves are copied to {}", done.display());
    }
    made
}

/// A number no other zone has.
pub(crate) fn drawn() -> u64 {
    RandomState::new().build_hasher().finish()
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn of_save(save: &str) -> anyhow::Result<Sheet> {
    Ok(Sheet::of_save(&serde_json::from_str(save)?))
}

/// What a save says of itself, which is its page's word.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    /// The last deed that is in it, by the page that made it.
    pub told: Option<Told>,
    /// The tables of the trades that are.
    pub settled: Vec<u32>,
}

impl Said {
    /// What makes no sense in it is as if it were not there.
    pub fn of(save: &str) -> Self {
        #[derive(Default, serde::Deserialize)]
        struct Says<'a> {
            #[serde(borrow)]
            told: Option<&'a RawValue>,
            #[serde(borrow)]
            settled: Option<&'a RawValue>,
        }
        let says: Says = serde_json::from_str(save).unwrap_or_default();
        let settled = says.settled.map(RawValue::get);
        let settled = settled.filter(|s| s.len() <= SETTLED * 16);
        let settled = settled.and_then(|s| serde_json::from_str(s).ok());
        Self {
            told: says.told.and_then(|t| serde_json::from_str(t.get()).ok()),
            settled: settled
                .filter(|s: &Vec<u32>| s.len() <= SETTLED)
                .unwrap_or_default(),
        }
    }

    #[cfg(test)]
    pub fn at(told: Told) -> Self {
        Self {
            told: Some(told),
            ..Self::default()
        }
    }
}

/// A sheet, less what need not be told of as the save has it, and with what the save calls the piles if it has yet to know.
fn saved(mut sheet: Sheet, save: &str) -> (Sheet, Said) {
    let said = Said::of(save);
    if let Some(told) = said.told {
        sheet.saved(told);
    }
    sheet.settles(&said.settled);
    if sheet.piles.is_none() {
        sheet.names(&serde_json::from_str(save).unwrap_or_default());
    }
    (sheet, said)
}

/// Whether a guest's character may come along to an account, which is so once.
fn adopts(tx: &Transaction<'_>, account: &str, now: i64) -> anyhow::Result<bool> {
    let first: Option<i64> = tx
        .query_row(
            "SELECT first_ms FROM adoption WHERE account = ?1",
            [account],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(first) = first {
        return Ok(now - first <= ADOPTS_MS);
    }
    let rows = tx.execute(
        "INSERT INTO adoption (account, first_ms) SELECT ?1, ?2 WHERE NOT EXISTS (
            SELECT 1 FROM character WHERE account = ?1 AND revision > 0)",
        params![account, now],
    )?;
    Ok(rows > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(saves: &Saves, account: &str) -> Vec<(u8, i64, Option<String>)> {
        let all = saves.all(account).unwrap();
        all.into_iter()
            .map(|k| (k.slot, k.revision, k.save.map(|s| s.get().to_owned())))
            .collect()
    }

    #[test]
    fn a_slot_is_its_accounts_own_and_goes_on_from_what_was_seen_of_it() {
        let saves = fresh();
        assert_eq!(
            saves.put("a", 1, 0, Does::Save("{}")).unwrap(),
            Put::Born(1, None)
        );
        assert_eq!(told(&saves, "a"), [(1, 1, Some("{}".into()))]);
        assert!(told(&saves, "b").is_empty());
        // Another page that has not seen that one cannot write over it.
        assert_eq!(
            saves.put("a", 1, 0, Does::Save("[1]")).unwrap(),
            Put::Behind(1)
        );
        assert_eq!(saves.put("a", 1, 1, Does::Empty).unwrap(), Put::At(2));
        assert_eq!(told(&saves, "a"), [(1, 2, None)]);
        assert_eq!(
            saves.put("a", 1, 2, Does::Save("{}")).unwrap(),
            Put::Born(3, None)
        );
    }

    #[test]
    fn the_last_few_before_it_are_kept_and_no_more() {
        let saves = fresh();
        for n in 0..9 {
            saves.put("a", 0, n, Does::Save(&n.to_string())).unwrap();
            // As if an hour had gone by, but for the last two.
            if n < 7 {
                let earlier = "UPDATE character SET written_ms = ?1";
                saves.db().execute(earlier, [n]).unwrap();
                let earlier = "UPDATE character_before SET written_ms = 0";
                saves.db().execute(earlier, []).unwrap();
            }
        }
        let db = saves.db();
        let mut each = db
            .prepare("SELECT save FROM character_before ORDER BY revision")
            .unwrap();
        let had: Vec<String> = each
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(had, ["3", "4", "5", "6", "7"]);
    }

    #[test]
    fn a_copy_is_made_once_a_day_and_the_oldest_let_go() {
        let dir = std::env::temp_dir().join(format!("psx-copies-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for day in 10..26 {
            std::fs::write(dir.join(format!("saves-2020-01-{day}.sqlite")), "").unwrap();
        }
        std::fs::write(dir.join("other"), "").unwrap();
        std::fs::write(dir.join(BEFORE_2), "").unwrap();
        let left = std::fs::File::create(dir.join("part-1.sqlite")).unwrap();
        left.set_modified(SystemTime::now() - LEFT * 2).unwrap();
        std::fs::write(dir.join("part-2.sqlite"), "").unwrap();
        let from = dir.with_extension("db");
        let saves = Saves::open(&from).unwrap();
        saves.put("a", 0, 0, Does::Save("1")).unwrap();
        // Those who save and join do not wait for it.
        let held = saves.clone();
        let busy = Connection::open(&from).unwrap();
        busy.execute_batch("BEGIN IMMEDIATE").unwrap();
        let made = held.copy(&dir).unwrap();
        busy.execute_batch("COMMIT").unwrap();
        saves.put("a", 0, 1, Does::Save("2")).unwrap();
        assert_eq!(saves.copy(&dir).unwrap(), made);
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), DAYS + 3);
        assert_eq!(
            names[..3],
            ["other", "part-2.sqlite", "saves-2020-01-13.sqlite"]
        );
        assert_eq!(names.pop().unwrap(), BEFORE_2);
        let copy = Saves::open(&dir.join(names.last().unwrap())).unwrap();
        assert_eq!(told(&copy, "a"), [(0, 1, Some("1".into()))]);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_file(from).unwrap();
    }

    #[test]
    fn a_copy_of_a_file_without_characters_is_none() {
        let dir = std::env::temp_dir().join(format!("psx-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, done) = (dir.join("from.sqlite"), dir.join("done.sqlite"));
        assert!(copied(&from, &done).is_err());
        assert!(!from.exists());
        Connection::open(&from)
            .unwrap()
            .execute_batch("CREATE TABLE other (n INTEGER)")
            .unwrap();
        assert!(copied(&from, &done).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_zones_have_the_file_at_once_and_it_outlives_them() {
        let dir = std::env::temp_dir().join(format!("psx-saves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        {
            let (old, new) = (Saves::open(&path).unwrap(), Saves::open(&path).unwrap());
            assert_eq!(
                old.put("a", 0, 0, Does::Save("1")).unwrap(),
                Put::Born(1, None)
            );
            assert_eq!(new.put("a", 0, 1, Does::Save("2")).unwrap(), Put::At(2));
            assert_eq!(old.put("a", 0, 1, Does::Save("3")).unwrap(), Put::Behind(2));
        }
        assert_eq!(
            told(&Saves::open(&path).unwrap(), "a"),
            [(0, 2, Some("2".into()))]
        );
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", SHAPE + 1).unwrap();
        assert!(Saves::open(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn fresh() -> Saves {
        Saves::on(Connection::open_in_memory().unwrap(), Path::new("")).unwrap()
    }

    fn coins(count: u32) -> Sheet {
        Sheet {
            have: [("coin".to_owned(), count)].into(),
            pages: vec![(7, count)],
            ..Sheet::starter()
        }
    }

    fn write(saves: &Saves, slot: u8, hold: &str, sheet: Sheet) -> bool {
        let (account, hold) = ("a".into(), hold.into());
        let one = Write {
            account,
            slot,
            hold,
            sheet,
            takes: Vec::new(),
            shelved: Vec::new(),
            shifts: Vec::new(),
        };
        saves.write(&[vec![one]], &[], now_ms()).unwrap()[0] == [Wrote::Done]
    }

    fn sheet(saves: &Saves, slot: u8) -> Option<Sheet> {
        let all = saves.all("a").unwrap();
        all.into_iter().find(|k| k.slot == slot)?.sheet
    }

    const COINS: &str = r#"{"skills":{"mining":5},"kept":{"grids":{"pack":{"placed":[
        {"item":{"item_ref":"coin","count":9}}]}}}}"#;

    #[test]
    fn a_file_from_before_sheets_is_copied_and_goes_by_its_saves_until_it_is_played() {
        let dir = std::env::temp_dir().join(format!("psx-shape-1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            r#"CREATE TABLE character (account TEXT NOT NULL, slot INTEGER NOT NULL,
                revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT,
                PRIMARY KEY (account, slot)) STRICT;
            CREATE TABLE character_before (account TEXT NOT NULL, slot INTEGER NOT NULL,
                revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT NOT NULL,
                PRIMARY KEY (account, slot, revision)) STRICT;
            INSERT INTO character VALUES ('a', 0, 4, 9, '{"n":1}'), ('a', 1, 2, 9, NULL);
            INSERT INTO character_before VALUES ('a', 0, 3, 8, '{}');
            PRAGMA user_version = 1;"#,
        )
        .unwrap();
        let shape = |db: &Connection| -> i32 {
            db.pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap()
        };
        let copies = dir.join("copies");
        let failed = Saves::open_with(&path, Some(&copies)).err().unwrap();
        assert!(
            format!("{failed:#}").contains("left as they were"),
            "{failed:#}"
        );
        assert_eq!(shape(&old), 1);
        std::fs::create_dir(&copies).unwrap();
        let saves = Saves::open_with(&path, Some(&copies)).unwrap();
        assert_eq!(shape(&old), SHAPE);
        let done = copies.join(BEFORE_2);
        let copy = Connection::open(&done).unwrap();
        assert_eq!(shape(&copy), 1);
        assert_eq!(
            told(&saves, "a"),
            [(0, 4, Some(r#"{"n":1}"#.into())), (1, 2, None)]
        );
        let all = saves.all("a").unwrap();
        assert_eq!(
            (&all[0].sheet, &all[1].sheet),
            (&Some(of_save("{}").unwrap()), &None)
        );
        assert_eq!((all[0].sheet_ms, all[1].sheet_ms), (Some(9), None));
        assert!(all[0].fresh && !all[1].fresh);

        // The release before still has the file open.
        let earlier = "UPDATE character SET save = ?1, revision = 5 WHERE slot = 0";
        old.execute(earlier, [COINS]).unwrap();
        assert_eq!(sheet(&saves, 0), Some(of_save(COINS).unwrap()));
        assert_eq!(saves.put("a", 0, 5, Does::Save("{}")).unwrap(), Put::At(6));
        assert_eq!(sheet(&saves, 0), Some(of_save("{}").unwrap()));
        saves.put("a", 0, 6, Does::Save(COINS)).unwrap();
        let loaded = saves.load("a", 0, "x", 1).unwrap().sheet;
        assert_eq!(loaded.have["coin"], 9);
        saves.put("a", 0, 7, Does::Save("{}")).unwrap();
        let again = Saves::open_with(&path, Some(&copies)).unwrap();
        assert_eq!(sheet(&again, 0), Some(loaded));
        assert!(!again.all("a").unwrap()[0].fresh);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_copy_before_is_made_beside_the_file_and_has_the_last_that_was_written() {
        let dir = std::env::temp_dir().join(format!("psx-before-2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let back = "DROP TABLE turn; DROP TABLE loose; DROP TABLE heap; DROP TRIGGER bags_stay; DROP TABLE shelf; DROP TABLE taken; ALTER TABLE character DROP COLUMN made_ms; DROP TABLE adoption; ALTER TABLE character DROP COLUMN sheet;
            ALTER TABLE character DROP COLUMN sheet_ms; ALTER TABLE character DROP COLUMN holder;
            ALTER TABLE character_before DROP COLUMN sheet; PRAGMA user_version = 1;";
        let copy = dir.join(BEFORE_2);
        drop(Saves::open(&path).unwrap());
        assert!(!copy.exists(), "a new file has nothing to be copied");
        for slot in 0..2 {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(back).unwrap();
            old.execute("INSERT INTO character VALUES ('a', ?1, 1, 1, '{}')", [slot])
                .unwrap();
            Saves::open(&path).unwrap();
            let count = "SELECT count(*) FROM character";
            let copy = Connection::open(&copy).unwrap();
            let had: i64 = copy.query_row(count, [], |r| r.get(0)).unwrap();
            assert_eq!(had, slot + 1);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// As the release before this left it, with one character that is played.
    const SHAPE_2: &str = r#"CREATE TABLE character (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT, sheet TEXT,
            sheet_ms INTEGER NOT NULL DEFAULT 0, holder TEXT, PRIMARY KEY (account, slot)) STRICT;
        CREATE TABLE character_before (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT NOT NULL, sheet TEXT,
            PRIMARY KEY (account, slot, revision)) STRICT;
        CREATE TABLE adoption (account TEXT NOT NULL PRIMARY KEY, first_ms INTEGER NOT NULL) STRICT;
        INSERT INTO character VALUES ('a', 0, 4, 9, '{}', '{"have":{"coin":7}}', 9, 'old');
        PRAGMA user_version = 2;"#;

    #[test]
    fn a_file_of_shape_2_is_copied_and_the_zone_that_has_it_open_goes_on() {
        let dir = std::env::temp_dir().join(format!("psx-shape-2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let old = Connection::open(&path).unwrap();
        old.pragma_update(None, "journal_mode", "WAL").unwrap();
        old.execute_batch(SHAPE_2).unwrap();
        let writes = "UPDATE character SET sheet = ?1, sheet_ms = 10
            WHERE account = 'a' AND slot = 0 AND holder = 'old'";
        let mut writes = old.prepare(writes).unwrap();
        writes.execute(["{}"]).unwrap();
        let copies = dir.join("copies");
        assert!(Saves::open_with(&path, Some(&copies)).is_err());
        writes.execute([r#"{"have":{"coin":8}}"#]).unwrap();
        std::fs::create_dir(&copies).unwrap();
        let saves = Saves::open_with(&path, Some(&copies)).unwrap();
        let copy = Connection::open(copies.join(BEFORE_3)).unwrap();
        let shape: i32 = copy
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(shape, 2);
        assert!(!copies.join(BEFORE_2).exists());

        // The zone that has it goes on writing until this one takes it.
        assert_eq!(writes.execute([r#"{"have":{"coin":9}}"#]).unwrap(), 1);
        old.execute(
            "INSERT INTO character (account, slot, revision, written_ms, sheet, sheet_ms, holder)
             VALUES ('b', 0, 0, 1, '{}', 1, 'old')",
            [],
        )
        .unwrap();
        let loaded = saves.load("a", 0, "new", 1).unwrap();
        assert_eq!((loaded.sheet.have["coin"], loaded.made_ms), (9, 0));
        assert_eq!(writes.execute(["{}"]).unwrap(), 0);
        drop(writes);
        let again = Saves::open_with(&path, Some(&copies)).unwrap();
        assert_eq!(sheet(&again, 0).unwrap().have["coin"], 9);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn take(kind: ZoneSourceKind, id: &str, count: u32, full_ms: i64) -> Take {
        Take {
            source: Source {
                kind,
                id: id.into(),
            },
            what: "coin".into(),
            count,
            most: 5,
            full_ms,
        }
    }

    fn takes(
        saves: &Saves,
        slot: u8,
        hold: &str,
        sheet: Sheet,
        takes: Vec<Take>,
        ms: i64,
    ) -> Wrote {
        let (account, hold) = ("a".into(), hold.into());
        let one = Write {
            account,
            slot,
            hold,
            sheet,
            takes,
            shelved: Vec::new(),
            shifts: Vec::new(),
        };
        saves
            .write(&[vec![one]], &[], ms)
            .unwrap()
            .remove(0)
            .remove(0)
    }

    #[test]
    fn a_sheet_and_what_it_took_are_written_together_or_neither() {
        let dir = std::env::temp_dir().join(format!("psx-taken-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let (old, new) = (Saves::open(&path).unwrap(), Saves::open(&path).unwrap());
        let (now, full) = (now_ms(), now_ms() + 1_800_000);
        let prop = |id, n| take(ZoneSourceKind::Prop, id, n, full);
        for (saves, slot, hold) in [(&old, 0, "x"), (&new, 1, "y")] {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
            saves.load("a", slot, hold, 1).unwrap();
        }
        assert_eq!(
            takes(&old, 0, "x", coins(3), vec![prop("c", 3)], now),
            Wrote::Done
        );
        // The other took it too, and something else with it.
        let had = vec![prop("d", 1), prop("c", 3)];
        let Wrote::Short(short, ..) = takes(&new, 1, "y", coins(4), had, now) else {
            panic!("it was had twice");
        };
        let is: Vec<_> = (short.iter())
            .map(|(s, c, _)| (s.id.as_str(), c.get("coin").copied()))
            .collect();
        assert_eq!(is, [("c", Some(3)), ("d", None)]);
        assert_eq!(sheet(&new, 1), Some(Sheet::starter()));
        assert_eq!(new.shared().unwrap().len(), 1);
        assert_eq!(
            takes(&new, 1, "y", coins(4), vec![prop("c", 2)], now),
            Wrote::Done
        );
        assert_eq!(old.shared().unwrap()[0].1["coin"], 5);
        // One who has it no more takes nothing down with them.
        new.load("a", 0, "z", 1).unwrap();
        assert_eq!(
            takes(&old, 0, "x", coins(9), vec![prop("e", 1)], now),
            Wrote::Lost
        );
        assert_eq!(old.shared().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_a_save_says_of_itself_is_taken_only_as_it_should_be() {
        let of = |settled: &str| Said::of(&format!("{{\"told\":[3,4],\"settled\":{settled}}}"));
        let all = |n: usize| format!("[{}]", vec!["4294967295"; n].join(","));
        assert_eq!(of("[1, 2]").settled, [1, 2]);
        assert_eq!(of(&all(64)).settled.len(), 64);
        let deep = "[".repeat(100) + &"]".repeat(100);
        for odd in [
            "null",
            "5",
            "\"5\"",
            "{\"0\":5}",
            "[1.5]",
            "[-1]",
            "[4294967296]",
            "[1,\"2\"]",
            "[[1]]",
            &deep,
            &all(65),
            &format!("[{}1]", " ".repeat(9_999)),
        ] {
            let said = of(odd);
            assert_eq!(said, Said::at((3, 4)), "{odd}");
        }
        let odd = Said::of("{\"told\":\"no\",\"settled\":[5]}");
        assert_eq!((odd.told, odd.settled), (None, vec![5]));
        assert_eq!(Said::of("{}"), Said::default());
        assert_eq!(Said::of("[1]"), Said::default());
    }

    #[test]
    fn several_sheets_are_written_together_or_none_of_them() {
        let saves = fresh();
        for (slot, hold) in [(0, "x"), (1, "y"), (2, "z")] {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
            saves.load("a", slot, hold, 1).unwrap();
        }
        let (now, full) = (now_ms(), now_ms() + 1_800_000);
        let one = |slot, hold: &str, n, takes| Write {
            account: "a".into(),
            slot,
            hold: hold.into(),
            sheet: coins(n),
            takes,
            shelved: Vec::new(),
            shifts: Vec::new(),
        };
        let chest = |n| vec![take(ZoneSourceKind::Prop, "c", n, full)];
        let has = || [0, 1, 2].map(|slot| sheet(&saves, slot).unwrap().have["coin"]);
        let first = has();
        let write = |all: Vec<Vec<Write>>| saves.write(&all, &[], now).unwrap();

        // One of the two is another's, in either place; whoever is by themselves is written.
        for at in 0..2 {
            let mut both = vec![one(0, "x", 7, chest(1)), one(1, "other", 8, Vec::new())];
            both.rotate_left(at);
            let mut done = write(vec![both, vec![one(2, "z", 9 + at as u32, Vec::new())]]);
            done[0].rotate_left(at);
            assert_eq!(done, [vec![Wrote::Parted, Wrote::Lost], vec![Wrote::Done]]);
            assert_eq!(has(), [first[0], first[1], 9 + at as u32]);
            assert!(saves.shared().unwrap().is_empty());
        }
        // One of them had more of a chest than is there.
        let done = write(vec![vec![
            one(0, "x", 7, chest(4)),
            one(1, "y", 8, chest(4)),
        ]]);
        assert!(matches!(
            done[0][..],
            [Wrote::Parted, Wrote::Short(ref filed, ..)] if filed[0].1.is_empty()
        ));
        assert_eq!(has()[..2], first[..2]);
        let done = write(vec![vec![
            one(0, "x", 7, chest(4)),
            one(1, "y", 8, chest(1)),
        ]]);
        assert_eq!(done, [[Wrote::Done, Wrote::Done]]);
        assert_eq!(has()[..2], [7, 8]);
        assert_eq!(saves.shared().unwrap()[0].1["coin"], 5);
    }

    #[test]
    fn what_is_full_again_goes_from_the_file_all_at_once() {
        let saves = fresh();
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        saves.load("a", 0, "x", 1).unwrap();
        let now = now_ms();
        let prop = |what: &str, full| Take {
            what: what.into(),
            ..take(ZoneSourceKind::Prop, "c", 1, full)
        };
        let count = || -> i64 {
            let all = "SELECT count(*) FROM taken";
            saves.db().query_row(all, [], |r| r.get(0)).unwrap()
        };
        let had = vec![
            prop("coin", now + 10),
            prop("potion", now + 20),
            take(ZoneSourceKind::Growth, "v", 1, now + 10),
        ];
        assert_eq!(takes(&saves, 0, "x", coins(1), had, now), Wrote::Done);
        assert_eq!(count(), 3);
        takes(&saves, 0, "x", coins(1), Vec::new(), now + 10);
        assert_eq!(count(), 2, "all of the chest is full at once");
        let source = |id: &str| Source {
            kind: ZoneSourceKind::Prop,
            id: id.into(),
        };
        let later = [("c", 3), ("c", 2), ("gone", 3)].map(|(id, blows)| Renewal {
            source: source(id),
            full_ms: now + 90,
            blows,
        });
        saves.write(&[], &later, now + 30).unwrap();
        let is = filed(&saves.db(), NOBODY, None, now + 30).unwrap();
        let has = [("coin", 1), ("potion", 1), (BLOWS, 3)].map(|(w, n)| (w.to_owned(), n));
        assert_eq!(
            is,
            [(source("c"), has.into(), now + 90)],
            "someone was near"
        );
        saves.write(&[], &[], now + 90).unwrap();
        assert_eq!(count(), 0);
    }

    #[test]
    fn what_a_character_had_goes_with_it_and_not_to_the_next_in_its_slot() {
        let saves = fresh();
        let far = now_ms() + 1_000_000;
        let grown = |id, n| take(ZoneSourceKind::Growth, id, n, far);
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        let made = saves.load("a", 0, "x", 1).unwrap();
        assert!(made.made_ms > 0 && made.own == Own::default());
        // They are all there were by then, so the last holds.
        let had = vec![grown("v", 1), grown("v", 4)];
        assert_eq!(takes(&saves, 0, "x", coins(1), had, now_ms()), Wrote::Done);
        assert_eq!(
            takes(&saves, 0, "x", coins(1), vec![grown("v", 5)], now_ms()),
            Wrote::Done
        );
        let again = saves.load("a", 0, "y", 1).unwrap();
        let mut own = Own::default();
        own.had(grown("v", 5).source, "coin".into(), 5, far);
        assert_eq!((again.own, again.made_ms), (own, made.made_ms));
        assert!(saves.shared().unwrap().is_empty());
        saves.put("a", 0, 1, Does::Empty).unwrap();
        saves.put("a", 0, 2, Does::Save("{}")).unwrap();
        assert_eq!(saves.load("a", 0, "z", 1).unwrap().own, Own::default());
    }

    #[test]
    fn only_who_holds_a_sheet_writes_it_and_erasing_ends_that() {
        let saves = fresh();
        saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        assert_eq!(sheet(&saves, 0), Some(Sheet::starter()));
        assert!(!write(&saves, 0, "x", coins(1)));
        assert!(!saves.load("a", 0, "x", 1).unwrap().unborn);
        assert!(write(&saves, 0, "x", coins(2)));
        assert_eq!(saves.load("a", 0, "y", 1).unwrap().sheet, coins(2));
        assert!(!saves.holds("a", 0, "x").unwrap() && saves.holds("a", 0, "y").unwrap());
        assert!(!write(&saves, 0, "x", coins(3)) && write(&saves, 0, "y", coins(4)));
        // A save leaves the sheet and who holds it alone.
        saves.put("a", 0, 1, Does::Save("{}")).unwrap();
        assert_eq!(sheet(&saves, 0), Some(coins(4)));
        assert_eq!(saves.put("a", 0, 2, Does::Empty).unwrap(), Put::At(3));
        assert!(!write(&saves, 0, "y", coins(5)));
        assert_eq!(sheet(&saves, 0), None);
        let aside: String = saves
            .db()
            .query_row(
                "SELECT sheet FROM character_before ORDER BY revision DESC",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(serde_json::from_str::<Sheet>(&aside).unwrap(), coins(4));
        saves.put("a", 0, 3, Does::Save("{}")).unwrap();
        assert_eq!(sheet(&saves, 0), Some(Sheet::starter()));
    }

    #[test]
    fn one_played_before_its_first_save_is_the_same_after_it() {
        let saves = fresh();
        assert!(saves.load("a", 0, "x", 7).unwrap().unborn);
        assert!(told(&saves, "a").is_empty());
        assert!(write(&saves, 0, "x", coins(2)));
        // The page that played it goes on; to another it is a new one.
        assert_eq!(saves.load("a", 0, "y", 7).unwrap().sheet, coins(2));
        let put = saves.put("a", 0, 0, Does::Save("{}")).unwrap();
        assert_eq!(
            (put, sheet(&saves, 0)),
            (Put::Born(1, None), Some(coins(2)))
        );
        assert!(write(&saves, 0, "y", coins(3)));
        saves.load("a", 1, "x", 7).unwrap();
        assert!(write(&saves, 1, "x", coins(2)));
        assert_eq!(saves.load("a", 1, "x", 8).unwrap().sheet, Sheet::starter());
        // Nor is it the same after a while.
        assert!(write(&saves, 1, "x", coins(2)));
        let earlier = "UPDATE character SET sheet_ms = 1 WHERE slot = 1";
        saves.db().execute(earlier, []).unwrap();
        saves.put("a", 1, 0, Does::Save("{}")).unwrap();
        assert_eq!(sheet(&saves, 1), Some(Sheet::starter()));
    }

    #[test]
    fn guests_come_along_once_and_only_to_an_account_with_none() {
        let saves = fresh();
        let adopted = |put: Put| matches!(put, Put::Born(_, Some(_)));
        let adopt = |account: &str, slot, revision| {
            let does = Does::Adopt(COINS);
            adopted(saves.put(account, slot, revision, does).unwrap())
        };
        assert!(adopt("a", 0, 0) && adopt("a", 2, 0));
        // It is as fresh as one from before sheets, which one born here never is.
        assert!(saves.all("a").unwrap()[1].fresh);
        saves.put("a", 2, 1, Does::Save("{}")).unwrap();
        assert_eq!(sheet(&saves, 2), Some(of_save("{}").unwrap()));
        saves.put("d", 0, 0, Does::Save(COINS)).unwrap();
        saves.put("d", 0, 1, Does::Save(COINS)).unwrap();
        let born = saves.all("d").unwrap().remove(0);
        assert_eq!((born.sheet, born.fresh), (Some(Sheet::starter()), false));
        saves.put("a", 0, 1, Does::Empty).unwrap();
        assert!(!adopt("a", 0, 2), "a slot that was used");
        saves
            .db()
            .execute("UPDATE adoption SET first_ms = first_ms - 86400001", [])
            .unwrap();
        assert!(!adopt("a", 1, 0), "too late");
        saves.put("b", 0, 0, Does::Save("{}")).unwrap();
        saves.put("b", 0, 1, Does::Empty).unwrap();
        assert!(!adopt("b", 1, 0), "it had one before");
        saves.load("c", 0, "x", 1).unwrap();
        assert!(adopt("c", 0, 0), "one only just joined with is none");
    }

    /// As the release before this left it, with one character that is played.
    const SHAPE_3: &str = r#"CREATE TABLE character (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT, sheet TEXT,
            sheet_ms INTEGER NOT NULL DEFAULT 0, holder TEXT, made_ms INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (account, slot)) STRICT;
        CREATE TABLE character_before (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT NOT NULL, sheet TEXT,
            PRIMARY KEY (account, slot, revision)) STRICT;
        CREATE TABLE adoption (account TEXT NOT NULL PRIMARY KEY, first_ms INTEGER NOT NULL) STRICT;
        CREATE TABLE taken (account TEXT NOT NULL, slot INTEGER NOT NULL, kind INTEGER NOT NULL,
            id TEXT NOT NULL, what TEXT NOT NULL, count INTEGER NOT NULL, full_ms INTEGER NOT NULL,
            PRIMARY KEY (account, slot, kind, id, what)) STRICT, WITHOUT ROWID;
        CREATE INDEX taken_full ON taken (full_ms);
        INSERT INTO character VALUES ('a', 0, 4, 9,
            '{"kept":{"grids":{"pack":{"placed":[{"item":{"item_ref":"coin","count":8}}]},
                "ally 0":{"placed":[{"item":{"item_ref":"coin","count":5}}]}}}}',
            '{"have":{"coin":7},"laid":{"coin":9}}', 9, 'old', 0);
        PRAGMA user_version = 3;"#;

    #[test]
    fn a_file_of_shape_3_is_copied_and_the_zone_that_has_it_open_takes_no_bag_away() {
        let dir = std::env::temp_dir().join(format!("psx-shape-3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let old = Connection::open(&path).unwrap();
        old.pragma_update(None, "journal_mode", "WAL").unwrap();
        old.execute_batch(SHAPE_3).unwrap();
        let writes = "UPDATE character SET sheet = ?1, sheet_ms = 10
            WHERE account = 'a' AND slot = 0 AND holder = ?2";
        let mut writes = old.prepare(writes).unwrap();
        let copies = dir.join("copies");
        assert!(Saves::open_with(&path, Some(&copies)).is_err());
        std::fs::create_dir(&copies).unwrap();
        let saves = Saves::open_with(&path, Some(&copies)).unwrap();
        let copy = Connection::open(copies.join(BEFORE_4)).unwrap();
        let shape: i32 = copy
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(shape, 3);
        let before = r#"{"have":{"coin":8},"laid":{"coin":9}}"#;
        assert_eq!(writes.execute([before, "old"]).unwrap(), 1);

        let loaded = saves.load("a", 0, "new", 1).unwrap();
        let mut played = loaded.sheet;
        assert_eq!((played.have["coin"], &played.bags), (8, &None));
        played.fill(&loaded.filling.unwrap());
        assert_eq!(played.bags.as_ref().unwrap()["ally 0"]["coin"], 5);
        assert_eq!(played.laid["coin"], 4);
        assert!(write(&saves, 0, "new", played.clone()));
        assert_eq!(writes.execute([before, "old"]).unwrap(), 0);
        assert!(saves.load("a", 0, "new", 1).unwrap().filling.is_none());

        // It goes back to the zone before for a moment, which knows of no bags.
        let takes = "UPDATE character SET holder = 'old', sheet = ?1";
        let without = Sheet {
            bags: None,
            ..played.clone()
        };
        let without = serde_json::to_string(&without).unwrap();
        old.execute(takes, [&without]).unwrap();
        assert_eq!(writes.execute([without.as_str(), "old"]).unwrap(), 1);
        let again = saves.load("a", 0, "new", 1).unwrap();
        assert!(again.filling.is_none(), "it would be filled twice");
        assert_eq!(again.sheet, played);
        // Erased there, it leaves nothing to the next.
        old.execute("UPDATE character SET sheet = NULL, holder = NULL", [])
            .unwrap();
        old.execute("UPDATE character SET sheet = '{}'", [])
            .unwrap();
        assert!(saves.load("a", 0, "new", 1).unwrap().sheet.bags.is_none());
        drop(writes);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn shelved(id: u32, how: How, until_ms: i64) -> Shelved {
        Shelved {
            house: "h".into(),
            id,
            how,
            until_ms,
        }
    }

    #[test]
    fn a_house_is_changed_with_the_sheet_or_not_at_all_whichever_zone_does_it() {
        let dir = std::env::temp_dir().join(format!("psx-shelf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let (old, new) = (Saves::open(&path).unwrap(), Saves::open(&path).unwrap());
        for (saves, slot, hold) in [(&old, 0, "x"), (&new, 1, "y")] {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
            saves.load("a", slot, hold, 1).unwrap();
        }
        let (now, far) = (now_ms(), now_ms() + 1_000_000);
        let does = |saves: &Saves, slot: u8, sheet, shelved, ms| {
            let one = Write {
                account: "a".into(),
                slot,
                hold: ["x", "y"][usize::from(slot)].into(),
                sheet,
                takes: Vec::new(),
                shelved,
                shifts: Vec::new(),
            };
            saves
                .write(&[vec![one]], &[], ms)
                .unwrap()
                .remove(0)
                .remove(0)
        };
        let puts = |id, into, kept| {
            let item = "apple".into();
            shelved(id, How::Puts { into, item, kept }, far)
        };
        let lifts = |id, kept| {
            let item = "apple".into();
            shelved(id, How::Lifts { item, kept }, far)
        };
        let gone = |id| shelved(id, How::Takes, far);
        let is = |item: Option<&str>, kept| {
            let item = item.map(Into::into);
            let until_ms = far;
            Some(Lies {
                item,
                kept,
                until_ms,
            })
        };

        assert_eq!(does(&old, 0, coins(1), vec![gone(1)], now), Wrote::Done);
        let both = vec![puts(9, 3, true), gone(1)];
        let Wrote::Short(_, spots, _) = does(&new, 1, coins(2), both, now) else {
            panic!("it was had twice");
        };
        let h = || "h".to_owned();
        assert_eq!(
            spots,
            [(h(), 1, is(None, false)), (h(), 3, None), (h(), 9, None)]
        );
        assert_eq!(sheet(&new, 1), Some(Sheet::starter()));
        // Nothing lies in what is gone, and nothing goes that is not there.
        for bad in [puts(8, 1, true), lifts(9, true), lifts(1, false)] {
            let wrote = does(&new, 1, coins(2), vec![bad.clone()], now);
            assert!(matches!(wrote, Wrote::Short(..)), "{bad:?}");
        }
        assert_eq!(
            does(&new, 1, coins(2), vec![puts(9, 3, true)], now),
            Wrote::Done
        );
        let wrote = does(&old, 0, coins(1), vec![puts(9, 3, true)], now);
        assert!(matches!(wrote, Wrote::Short(..)));
        let all = [(h(), 1, is(None, false)), (h(), 9, is(Some("apple"), true))];
        assert_eq!(old.shelves().unwrap(), all);
        // As a guest's it would have to be paid for by the allowance.
        assert!(matches!(
            does(&old, 0, coins(1), vec![lifts(9, false)], now),
            Wrote::Short(..)
        ));
        // There and back in one write.
        let twice = vec![lifts(9, true), puts(9, 3, true), lifts(9, true)];
        assert_eq!(does(&old, 0, coins(3), twice, now), Wrote::Done);

        assert!(old.asides(&[puts(9, 3, false)], now).unwrap().is_empty());
        let short = new.asides(&[puts(9, 3, false), puts(7, 3, false)], now);
        let short = short.unwrap();
        assert_eq!(short, [(h(), 3, None), (h(), 9, is(Some("apple"), false))]);
        assert_eq!(new.shelves().unwrap().len(), 3);
        does(&old, 0, coins(3), Vec::new(), far);
        assert!(new.shelves().unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const SHAPE_4: &str = r#"CREATE TABLE character (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT, sheet TEXT,
            sheet_ms INTEGER NOT NULL DEFAULT 0, holder TEXT, made_ms INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (account, slot)) STRICT;
        CREATE TABLE character_before (account TEXT NOT NULL, slot INTEGER NOT NULL,
            revision INTEGER NOT NULL, written_ms INTEGER NOT NULL, save TEXT NOT NULL, sheet TEXT,
            PRIMARY KEY (account, slot, revision)) STRICT;
        CREATE TABLE adoption (account TEXT NOT NULL PRIMARY KEY, first_ms INTEGER NOT NULL) STRICT;
        CREATE TABLE taken (account TEXT NOT NULL, slot INTEGER NOT NULL, kind INTEGER NOT NULL,
            id TEXT NOT NULL, what TEXT NOT NULL, count INTEGER NOT NULL, full_ms INTEGER NOT NULL,
            PRIMARY KEY (account, slot, kind, id, what)) STRICT, WITHOUT ROWID;
        CREATE INDEX taken_full ON taken (full_ms);
        CREATE TABLE shelf (house TEXT NOT NULL, id INTEGER NOT NULL, item TEXT,
            kept INTEGER NOT NULL, full_ms INTEGER NOT NULL,
            PRIMARY KEY (house, id)) STRICT, WITHOUT ROWID;
        CREATE TRIGGER bags_stay AFTER UPDATE OF sheet ON character
        WHEN json_type(OLD.sheet, '$.bags') IS NOT NULL
            AND NEW.sheet IS NOT NULL AND json_type(NEW.sheet, '$.bags') IS NULL
        BEGIN
            UPDATE character
            SET sheet = json_set(NEW.sheet, '$.bags', json_extract(OLD.sheet, '$.bags'))
            WHERE account = NEW.account AND slot = NEW.slot;
        END;
        INSERT INTO character VALUES ('a', 0, 4, 9,
            '{"told":[3,2],"drops":[{"item":"coin","count":4}]}',
            '{"have":{"coin":7},"laid":{"coin":4},"pages":[[3,5]],"bags":{"ally 0":{"arrow":2}}}',
            9, 'old', 0);
        INSERT INTO shelf VALUES ('h', 3, 'apple', 1, 9000000000000);
        PRAGMA user_version = 4;"#;

    #[test]
    fn a_file_of_shape_4_is_copied_and_the_zone_that_has_it_open_writes_on() {
        let dir = std::env::temp_dir().join(format!("psx-shape-4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let old = Connection::open(&path).unwrap();
        old.pragma_update(None, "journal_mode", "WAL").unwrap();
        old.execute_batch(SHAPE_4).unwrap();
        let shape = |db: &Connection| -> i32 {
            db.pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap()
        };
        let copies = dir.join("copies");
        assert!(Saves::open_with(&path, Some(&copies)).is_err());
        assert_eq!(shape(&old), 4);
        std::fs::create_dir(&copies).unwrap();
        let saves = Saves::open_with(&path, Some(&copies)).unwrap();
        assert_eq!((shape(&old), saves.turn()), (5, 1));
        let copy = Connection::open(copies.join(BEFORE_5)).unwrap();
        assert_eq!(shape(&copy), 4);

        // What an earlier page laid is still that player's own, and not on the ground as well.
        assert!(saves.heaps(None).unwrap().unwrap().1.is_empty());
        assert_eq!(saves.shelves().unwrap().len(), 1);
        let writes = "UPDATE character SET sheet = ?1, sheet_ms = 10
            WHERE account = 'a' AND slot = 0 AND holder = 'old'";
        let sheet = r#"{"have":{"coin":8},"laid":{"coin":4},"pages":[[3,6]],"bags":{}}"#;
        assert_eq!(old.execute(writes, [sheet]).unwrap(), 1);
        let loaded = saves.load("a", 0, "new", 1).unwrap();
        let has = (loaded.sheet.have["coin"], loaded.sheet.laid["coin"]);
        assert_eq!((has, loaded.said.told), ((8, 4), Some((3, 2))));
        assert_eq!(Saves::open(&path).unwrap().turn(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn heap(id: u64, until_ms: i64) -> Heap {
        let sword = Loose {
            item: "iron-sword".into(),
            count: 1,
            wear: 7,
            tier: 2,
            of: Some("oak".into()),
            print: Some(3),
            sigil: Some("sigil-of-the-edge".into()),
        };
        let coins = Loose {
            item: "coin".into(),
            count: 5,
            ..Loose::default()
        };
        Heap {
            id,
            whose: ("a".into(), 0),
            page: u32::MAX,
            seq: 4,
            at: [1.5, -2.25, 0.1],
            below: true,
            until_ms,
            young: true,
            items: [(1, sword), (2, coins)].into(),
        }
    }

    #[test]
    fn the_ground_is_changed_with_the_sheet_or_not_at_all_whichever_zone_does_it() {
        let dir = std::env::temp_dir().join(format!("psx-heap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("saves.sqlite");
        let (old, new) = (Saves::open(&path).unwrap(), Saves::open(&path).unwrap());
        assert_ne!(old.turn(), new.turn());
        for (saves, slot, hold) in [(&old, 0, "x"), (&new, 1, "y")] {
            saves.put("a", slot, 0, Does::Save("{}")).unwrap();
            saves.load("a", slot, hold, 1).unwrap();
        }
        let (now, far) = (now_ms(), now_ms() + 1_000_000);
        let does = |saves: &Saves, slot: u8, sheet, shifts, ms| {
            let one = Write {
                account: "a".into(),
                slot,
                hold: ["x", "y"][usize::from(slot)].into(),
                sheet,
                takes: Vec::new(),
                shelved: Vec::new(),
                shifts,
            };
            saves
                .write(&[vec![one]], &[], ms)
                .unwrap()
                .remove(0)
                .remove(0)
        };
        let lays = |id| Shift::Lays(heap(id, far).into());
        let takes = |heap, number, count| Shift::Takes {
            heap,
            number,
            count,
        };
        let is = |saves: &Saves| saves.heaps(None).unwrap().unwrap().1;
        let (at, _) = new.heaps(None).unwrap().unwrap();
        assert!(new.heaps(Some(at)).unwrap().is_none());

        let big = u64::from(old.turn()) << 32 | 1;
        assert_eq!(does(&old, 0, coins(1), vec![lays(big)], now), Wrote::Done);
        let (at, all) = new.heaps(Some(at)).unwrap().unwrap();
        assert_eq!(all, [heap(big, far)]);
        // It does not have to read what it wrote itself.
        let both = vec![takes(big, 2, 2), takes(big, 2, 1)];
        assert_eq!(does(&new, 1, coins(2), both, now), Wrote::Done);
        assert!(new.heaps(Some(at)).unwrap().is_none());
        assert_eq!(is(&old)[0].items[&2].count, 2);

        // More than there is, and all that was done with it.
        for (heap, number, count) in [(big, 2, 3), (big, 3, 1), (9, 1, 1)] {
            let both = vec![takes(big, 1, 1), lays(77), takes(heap, number, count)];
            let Wrote::Short(_, _, found) = does(&old, 0, coins(9), both, now) else {
                panic!("it was had twice");
            };
            assert_eq!(found[found.len() - 1].0, big.max(heap));
            let left = found.iter().find(|f| f.0 == big).unwrap();
            assert_eq!(left.1.as_ref().unwrap().items.len(), 2);
            assert_eq!(found.iter().any(|f| f.1.is_none()), heap == 9);
        }
        assert_eq!(sheet(&old, 0), Some(coins(1)));
        assert_eq!(is(&old).len(), 1);

        // The last of it takes the heap along, and there and back is one write.
        let rest = vec![takes(big, 1, 1), takes(big, 2, 2)];
        assert_eq!(does(&old, 0, coins(3), rest, now), Wrote::Done);
        let twice = vec![lays(5), takes(5, 1, 1), takes(5, 2, 5)];
        assert_eq!(does(&new, 1, coins(3), twice, now), Wrote::Done);
        let rows = |table: &str| -> u32 {
            let all = format!("SELECT count(*) FROM {table}");
            old.db().query_row(&all, [], |r| r.get(0)).unwrap()
        };
        assert_eq!((rows("heap"), rows("loose")), (0, 0));

        // One that made room at a time, and one at once; neither has to be there.
        let goes = |heap, from_ms| Shift::Goes { heap, from_ms };
        let all = vec![lays(5), lays(6), goes(5, Some(now)), goes(6, None)];
        assert_eq!(does(&old, 0, coins(3), all, now), Wrote::Done);
        let gone = vec![goes(8, None), goes(8, Some(now)), takes(5, 2, 1)];
        assert_eq!(does(&new, 1, coins(3), gone, now + 9), Wrote::Done);
        assert_eq!((rows("heap"), rows("loose")), (1, 2));
        does(&new, 1, coins(3), Vec::new(), now + GRACE_MS);
        assert_eq!((rows("heap"), rows("loose")), (0, 0));

        // What stays is there for whoever opens the file, before the rest of its heap is out of it and after.
        let mut mixed = heap(7, now);
        mixed.items.get_mut(&1).unwrap().item = STAYS[0].into();
        let lays = vec![Shift::Lays(mixed.into())];
        assert_eq!(does(&old, 0, coins(3), lays, now), Wrote::Done);
        for (after, until_ms) in [(GRACE_MS - 1, now), (GRACE_MS, FOREVER)] {
            does(&new, 1, coins(3), Vec::new(), now + after);
            let [ref last] = is(&new)[..] else {
                panic!("it is gone");
            };
            assert_eq!(last.items[&1].item, STAYS[0]);
            assert_eq!(last.until_ms, until_ms);
        }
        assert_eq!((rows("heap"), rows("loose")), (1, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
