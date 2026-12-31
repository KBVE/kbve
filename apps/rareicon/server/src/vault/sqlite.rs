//! The [`Shelf`] that survives a restart. One connection, owned by one thread:
//! a flush is a message, so a slow disk stalls this thread and never a tick.
//!
//! The lease is what keeps two worlds off one file. A superseded world can
//! still be draining as its successor starts, and each would otherwise replay
//! its own idea of the world over the other's.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};

use super::{Change, Record, Shelf};

/// The table shape, as `PRAGMA user_version`. Each record's body has its own.
const SHAPE: i32 = 1;

/// How long a world that died without letting go keeps its successor waiting.
const LEASE: Duration = Duration::from_secs(30);

const RENEW_EVERY: Duration = Duration::from_secs(10);

const ASK_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug)]
pub enum Refused {
    Sqlite(rusqlite::Error),
    /// Another world still writes here.
    Held(String),
    /// Written by a newer server: a rollback must not touch it.
    Newer(i32),
    /// Made on other land than it was asked to open on.
    Ground(Ground),
}

/// The land a save was made on: the seed, and the world-gen that built it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ground {
    pub seed: u32,
    pub generation: u32,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::Sqlite(fault) => write!(f, "{fault}"),
            Refused::Held(by) => write!(f, "the save is held by {by}"),
            Refused::Newer(shape) => write!(f, "the save is shape {shape}, this server {SHAPE}"),
            Refused::Ground(made) => write!(
                f,
                "the save was made on seed {:#x}, world-gen {}",
                made.seed, made.generation
            ),
        }
    }
}

impl From<rusqlite::Error> for Refused {
    fn from(fault: rusqlite::Error) -> Self {
        Refused::Sqlite(fault)
    }
}

enum Order {
    Write(Vec<Change>),
    Read(String, Sender<rusqlite::Result<Vec<Record>>>),
    Copy(String, Sender<Option<String>>),
    Close,
}

pub struct Sqlite {
    orders: Sender<Order>,
    writer: Mutex<Option<JoinHandle<()>>>,
    lost: Arc<AtomicBool>,
}

impl Sqlite {
    /// Blocks for up to `wait` on a world that holds the lease.
    pub fn open(path: &Path, owner: &str, wait: Duration) -> Result<Self, Refused> {
        Self::open_on(path, owner, wait, None)
    }

    /// As [`Sqlite::open`], refusing a save made on other land than `ground`
    /// and marking a new one as made on it.
    pub fn open_on(
        path: &Path,
        owner: &str,
        wait: Duration,
        ground: Option<Ground>,
    ) -> Result<Self, Refused> {
        let mut db = Connection::open(path)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.busy_timeout(Duration::from_secs(5))?;
        shape(&mut db)?;

        let asked = SystemTime::now();
        while let Some(by) = take_lease(&mut db, owner)? {
            if asked.elapsed().unwrap_or(wait) >= wait {
                return Err(Refused::Held(by));
            }
            info!("the save is held by {by}; waiting");
            thread::sleep(ASK_EVERY);
        }
        if let Some(ground) = ground
            && let Err(refused) = stand_on(&mut db, ground)
        {
            let_go(&db, owner)?;
            return Err(refused);
        }

        let (orders, heard) = mpsc::channel();
        let owner = owner.to_owned();
        let lost = Arc::new(AtomicBool::new(false));
        let told = lost.clone();
        let writer = thread::Builder::new()
            .name("vault".into())
            .spawn(move || write_on(db, owner, heard, told))
            .expect("a thread can be started at boot");
        Ok(Self {
            orders,
            writer: Mutex::new(Some(writer)),
            lost,
        })
    }
}

impl Shelf for Sqlite {
    fn write(&self, changes: Vec<Change>) {
        let _ = self.orders.send(Order::Write(changes));
    }

    fn read(&self, scope: &str) -> Vec<Record> {
        let (answer, answered) = mpsc::channel();
        let _ = self.orders.send(Order::Read(scope.to_owned(), answer));
        // Not an empty answer: a save that reads as nothing gets written over.
        answered
            .recv()
            .expect("the writer outlives a load")
            .expect("the save can be read")
    }

    fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    fn copy_beside(&self, why: &str) -> Option<String> {
        let (answer, answered) = mpsc::channel();
        let _ = self.orders.send(Order::Copy(why.to_owned(), answer));
        answered.recv().ok().flatten()
    }

    fn close(&self) {
        let _ = self.orders.send(Order::Close);
        let writer = self.writer.lock().map(|mut held| held.take());
        if let Ok(Some(writer)) = writer {
            let _ = writer.join();
        }
    }
}

impl Drop for Sqlite {
    fn drop(&mut self) {
        self.close();
    }
}

/// The save at `live` as one file, consistent, with no journal beside it and
/// no lease, so a restore need not wait one out. `live` is only read, so the
/// world on it goes on writing. `to` must not exist.
pub(super) fn copy_out(live: &Path, to: &Path) -> rusqlite::Result<()> {
    copy_from(&reading(live)?, to)
}

fn copy_from(db: &Connection, to: &Path) -> rusqlite::Result<()> {
    db.execute("VACUUM INTO ?1", params![to.to_string_lossy()])?;
    let copy = Connection::open(to)?;
    copy.pragma_update(None, "journal_mode", "MEMORY")?;
    copy.execute(
        "DELETE FROM meta WHERE key IN ('lease_owner', 'lease_until')",
        [],
    )?;
    Ok(())
}

/// `<file>.<why>`, as [`copy_out`] makes it; one already there is the older
/// copy and is kept.
fn copy_beside(db: &Connection, why: &str) -> Option<String> {
    let to = format!("{}.{why}", db.path().filter(|path| !path.is_empty())?);
    if Path::new(&to).exists() {
        return Some(to);
    }
    match copy_from(db, Path::new(&to)) {
        Ok(()) => Some(to),
        Err(fault) => {
            error!("could not copy the save to {to}: {fault}");
            None
        }
    }
}

/// A copy as [`copy_out`] makes, over whatever is at `to`, of a save its world
/// has closed. Not opened read-only: that would leave a journal beside `live`,
/// which then looks played since.
pub fn export(live: &Path, to: &Path) -> rusqlite::Result<()> {
    let db = Connection::open_with_flags(
        live,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = std::fs::remove_file(to);
    copy_from(&db, to)
}

/// The most a copy of the save at `live` can take, in bytes.
pub(super) fn size(live: &Path) -> rusqlite::Result<u64> {
    let db = reading(live)?;
    let of = |pragma| db.pragma_query_value(None, pragma, |row| row.get::<_, i64>(0));
    Ok(of("page_count")?.unsigned_abs() * of("page_size")?.unsigned_abs())
}

fn reading(live: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open_with_flags(
        live,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_secs(5))?;
    Ok(db)
}

/// The land the save at `path` was made on, read without a lease or a write,
/// so neither the file nor its time is touched: `None` for no save, or one
/// that has never said.
pub fn ground(path: &Path) -> rusqlite::Result<Option<Ground>> {
    if !path.exists() {
        return Ok(None);
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let has_meta: bool = db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')",
        [],
        |row| row.get(0),
    )?;
    if !has_meta {
        return Ok(None);
    }
    made_on(&db)
}

fn made_on(db: &Connection) -> rusqlite::Result<Option<Ground>> {
    db.query_row(
        "SELECT CAST(s.value AS INTEGER), CAST(g.value AS INTEGER) FROM meta s, meta g
         WHERE s.key = 'seed' AND g.key = 'gen'",
        [],
        |row| {
            Ok(Ground {
                seed: row.get(0)?,
                generation: row.get(1)?,
            })
        },
    )
    .optional()
}

/// Refuses a save made on other land, and marks one that never said as made
/// on `ground`.
fn stand_on(db: &mut Connection, ground: Ground) -> Result<(), Refused> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    match made_on(&tx)? {
        Some(made) if made != ground => return Err(Refused::Ground(made)),
        Some(_) => return Ok(()),
        None => {}
    }
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('seed', ?1), ('gen', ?2)",
        params![ground.seed.to_string(), ground.generation.to_string()],
    )?;
    tx.commit()?;
    Ok(())
}

fn shape(db: &mut Connection) -> Result<(), Refused> {
    let found: i32 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if found > SHAPE {
        return Err(Refused::Newer(found));
    }
    if found < 1 {
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE record (
                 scope   TEXT    NOT NULL,
                 key     TEXT    NOT NULL,
                 version INTEGER NOT NULL,
                 body    BLOB    NOT NULL,
                 at      INTEGER NOT NULL,
                 PRIMARY KEY (scope, key)
             ) WITHOUT ROWID;
             CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
             PRAGMA user_version = 1;",
        )?;
        tx.commit()?;
    }
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

fn holder(db: &Connection) -> rusqlite::Result<Option<(String, i64)>> {
    db.query_row(
        "SELECT o.value, CAST(u.value AS INTEGER) FROM meta o, meta u
         WHERE o.key = 'lease_owner' AND u.key = 'lease_until'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
}

fn hold(db: &Connection, owner: &str) -> rusqlite::Result<()> {
    let until = now_ms() + LEASE.as_millis() as i64;
    db.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('lease_owner', ?1), ('lease_until', ?2)",
        params![owner, until.to_string()],
    )?;
    Ok(())
}

/// `None` once held, or who has it.
fn take_lease(db: &mut Connection, owner: &str) -> rusqlite::Result<Option<String>> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if let Some((by, until)) = holder(&tx)?
        && by != owner
        && until > now_ms()
    {
        return Ok(Some(by));
    }
    hold(&tx, owner)?;
    tx.commit()?;
    Ok(None)
}

/// Whether the lease is still ours. A world that slept past it has been
/// replaced, and what it still holds is older than what is on the shelf.
fn keep_lease(db: &mut Connection, owner: &str) -> rusqlite::Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if holder(&tx)?.is_none_or(|(by, _)| by != owner) {
        return Ok(false);
    }
    hold(&tx, owner)?;
    tx.commit()?;
    Ok(true)
}

fn commit(db: &mut Connection, owner: &str, changes: &[Change]) -> rusqlite::Result<bool> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if holder(&tx)?.is_none_or(|(by, _)| by != owner) {
        return Ok(false);
    }
    hold(&tx, owner)?;
    {
        let mut put = tx.prepare_cached(
            "INSERT OR REPLACE INTO record (scope, key, version, body, at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        let mut delete = tx.prepare_cached("DELETE FROM record WHERE scope = ?1 AND key = ?2")?;
        let at = now_ms();
        for (scope, key, change) in changes {
            match change {
                Some((version, body)) => put.execute(params![scope, key, version, body, at])?,
                None => delete.execute(params![scope, key])?,
            };
        }
    }
    tx.commit()?;
    Ok(true)
}

fn read(db: &Connection, scope: &str) -> rusqlite::Result<Vec<Record>> {
    let mut rows =
        db.prepare_cached("SELECT key, version, body FROM record WHERE scope = ?1 ORDER BY key")?;
    rows.query_map(params![scope], |row| {
        Ok(Record {
            scope: scope.to_owned(),
            key: row.get(0)?,
            version: row.get(1)?,
            body: row.get(2)?,
        })
    })?
    .collect()
}

fn let_go(db: &Connection, owner: &str) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM meta WHERE key IN ('lease_owner', 'lease_until')
         AND EXISTS (SELECT 1 FROM meta WHERE key = 'lease_owner' AND value = ?1)",
        params![owner],
    )?;
    Ok(())
}

fn write_on(mut db: Connection, owner: String, heard: Receiver<Order>, lost: Arc<AtomicBool>) {
    // Held over a failed commit and tried again with the next batch, by key so
    // a disk that stays full holds one copy of each row.
    let mut failed: HashMap<(String, String), Change> = HashMap::new();
    let mut ours = true;
    loop {
        match heard.recv_timeout(RENEW_EVERY) {
            Ok(Order::Write(changes)) => {
                for change in changes {
                    failed.insert((change.0.clone(), change.1.clone()), change);
                }
                if !ours {
                    failed.clear();
                    continue;
                }
                let batch: Vec<Change> = failed.values().cloned().collect();
                match commit(&mut db, &owner, &batch) {
                    Ok(true) => failed.clear(),
                    Ok(false) => {
                        error!("the save's lease has gone to another world; writing no more");
                        lost.store(true, Ordering::Release);
                        ours = false;
                    }
                    Err(fault) => error!("could not save {} changes: {fault}", failed.len()),
                }
            }
            Ok(Order::Read(scope, answer)) => {
                let _ = answer.send(read(&db, &scope));
            }
            Ok(Order::Copy(why, answer)) => {
                let _ = answer.send(copy_beside(&db, &why));
            }
            Err(RecvTimeoutError::Timeout) if ours => match keep_lease(&mut db, &owner) {
                Ok(true) => {}
                Ok(false) => {
                    error!("the save's lease has gone to another world; writing no more");
                    lost.store(true, Ordering::Release);
                    ours = false;
                }
                Err(fault) => error!("could not renew the save's lease: {fault}"),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Order::Close) | Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if ours {
        let batch: Vec<Change> = failed.values().cloned().collect();
        if !batch.is_empty()
            && let Err(fault) = commit(&mut db, &owner, &batch)
        {
            error!("lost {} changes closing the save: {fault}", failed.len());
        }
        if let Err(fault) = let_go(&db, &owner) {
            error!("could not let go of the save's lease: {fault}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new(named: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "rareicon-vault-{named}-{}-{}",
                std::process::id(),
                now_ms()
            ));
            std::fs::create_dir_all(&dir).expect("the temp dir is writable");
            Self(dir.join("world.sqlite"))
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            if let Some(dir) = self.0.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    fn put(key: &str, body: u8) -> Change {
        ("player".into(), key.into(), Some((1, vec![body])))
    }

    fn open(place: &Place, owner: &str) -> Result<Sqlite, Refused> {
        Sqlite::open(&place.0, owner, Duration::ZERO)
    }

    #[test]
    fn what_was_written_is_there_after_a_restart() {
        let place = Place::new("restart");
        let first = open(&place, "first").expect("a new file opens");
        first.write(vec![put("ash", 7), put("bryn", 8)]);
        first.write(vec![("player".into(), "bryn".into(), None)]);
        first.close();

        let second = open(&place, "second").expect("the lease was let go");
        let found = second.read("player");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].body[0]), ("ash", 7));
    }

    #[test]
    fn a_held_save_refuses_a_second_world() {
        let place = Place::new("held");
        let first = open(&place, "first").expect("a new file opens");
        match open(&place, "second") {
            Err(Refused::Held(by)) => assert_eq!(by, "first"),
            _ => panic!("two worlds were let onto one file"),
        }
        first.close();
        assert!(open(&place, "second").is_ok());
    }

    #[test]
    fn a_dead_worlds_lease_runs_out_and_it_writes_no_more() {
        let place = Place::new("dead");
        let first = open(&place, "first").expect("a new file opens");
        let db = Connection::open(&place.0).expect("the file is there");
        db.execute("UPDATE meta SET value = '0' WHERE key = 'lease_until'", [])
            .expect("the lease is there");

        let second = open(&place, "second").expect("the lease has run out");
        first.write(vec![put("ash", 1)]);
        first.close();
        second.write(vec![put("bryn", 2)]);

        let found = second.read("player");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].key, "bryn");
    }

    #[test]
    fn a_save_from_a_newer_server_is_left_alone() {
        let place = Place::new("newer");
        open(&place, "first").expect("a new file opens").close();
        let db = Connection::open(&place.0).expect("the file is there");
        db.pragma_update(None, "user_version", SHAPE + 1)
            .expect("the file is writable");
        drop(db);
        assert!(matches!(open(&place, "second"), Err(Refused::Newer(_))));
    }

    #[test]
    fn an_export_replaces_what_was_there_and_leaves_no_journal() {
        let place = Place::new("export");
        let first = open(&place, "first").expect("a new file opens");
        first.write(vec![put("ash", 7)]);
        first.close();
        let to = place.0.with_file_name("copy.sqlite");
        std::fs::write(&to, b"half a copy").expect("the dir is writable");
        export(&place.0, &to).expect("a closed save exports");

        let mut journal = place.0.clone().into_os_string();
        journal.push("-wal");
        assert!(!Path::new(&journal).exists());
        let copy = Sqlite::open(&to, "second", Duration::ZERO).expect("the copy is not held");
        assert_eq!(copy.read("player")[0].body, vec![7]);
    }

    #[test]
    fn a_copy_beside_is_made_before_later_writes_and_never_over_an_older_one() {
        let place = Place::new("beside");
        let first = open(&place, "first").expect("a new file opens");
        first.write(vec![put("ash", 7)]);
        let copy = first
            .copy_beside("before-player-3")
            .expect("a copy is made");
        first.write(vec![put("ash", 8)]);
        assert_eq!(first.copy_beside("before-player-3").as_ref(), Some(&copy));
        first.close();

        let kept = Sqlite::open(Path::new(&copy), "second", Duration::ZERO)
            .expect("the copy holds no lease");
        assert_eq!(kept.read("player")[0].body, vec![7]);
        assert_eq!(
            open(&place, "third").unwrap().read("player")[0].body,
            vec![8]
        );
    }

    #[test]
    fn a_save_opens_only_on_the_land_it_was_made_on() {
        let place = Place::new("ground");
        let made = Ground {
            seed: 0x5EED_0001,
            generation: 1,
        };
        assert_eq!(ground(&place.0).expect("no save reads as none"), None);
        let first = Sqlite::open_on(&place.0, "first", Duration::ZERO, Some(made))
            .expect("a new file opens");
        first.close();
        assert_eq!(ground(&place.0).expect("it reads"), Some(made));

        for other in [
            Ground { seed: 7, ..made },
            Ground {
                generation: 2,
                ..made
            },
        ] {
            match Sqlite::open_on(&place.0, "second", Duration::ZERO, Some(other)) {
                Err(Refused::Ground(found)) => assert_eq!(found, made),
                _ => panic!("a save was opened on other land"),
            }
        }
        let again = Sqlite::open_on(&place.0, "third", Duration::ZERO, Some(made))
            .expect("a refusal let go of the lease");
        again.close();
        assert!(open(&place, "fourth").is_ok(), "an open that asks no land");
    }

    #[test]
    fn a_save_that_never_said_its_land_is_marked_with_it() {
        let place = Place::new("unmarked");
        open(&place, "first").expect("a new file opens").close();
        assert_eq!(ground(&place.0).expect("it reads"), None);
        let made = Ground {
            seed: 9,
            generation: 1,
        };
        Sqlite::open_on(&place.0, "second", Duration::ZERO, Some(made))
            .expect("an unmarked save opens")
            .close();
        assert_eq!(ground(&place.0).expect("it reads"), Some(made));
    }

    #[test]
    fn a_flush_is_all_or_nothing() {
        let place = Place::new("atomic");
        let mut db = Connection::open(&place.0).expect("a new file opens");
        shape(&mut db).expect("the tables are made");
        take_lease(&mut db, "first").expect("the lease is free");
        db.execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON record WHEN NEW.key = 'bryn'
             BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .expect("the trigger is made");

        assert!(commit(&mut db, "first", &[put("ash", 1), put("bryn", 2)]).is_err());
        assert!(read(&db, "player").expect("it reads").is_empty());
    }
}
