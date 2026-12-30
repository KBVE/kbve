//! A database on a thread of its own, for an app whose frames cannot wait for the disk.

use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::Duration,
};

use crate::{EmbedDb, EmbedError, EmbedValue, QueryResult, Result, params_from_values};

const RETRY: Duration = Duration::from_secs(2);

/// Statements that are saved together or not at all.
pub type Writes = Vec<(&'static str, Vec<EmbedValue>)>;
type Then = Box<dyn FnOnce(QueryResult) + Send>;
type Also = Box<dyn FnMut() -> io::Result<()> + Send>;

enum Job {
    Write(Writes),
    Also(Also),
    Read(&'static str, Vec<EmbedValue>, Then),
    Ask(&'static str, Vec<EmbedValue>, Sender<Result<QueryResult>>),
    Flush(Sender<bool>),
}

#[derive(Default)]
struct Shared {
    failed: AtomicBool,
    changed: AtomicI64,
}

/// Writes are queued, saved together, and tried again when the disk refuses them.
/// Dropping it saves what is queued.
pub struct BackgroundDb {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    set_aside: Option<PathBuf>,
}

impl BackgroundDb {
    /// Waits until the file is open and `migrations` have run. A broken file is
    /// moved aside, never written over; one with newer migrations is refused.
    pub fn open(path: impl AsRef<Path>, migrations: &'static [&'static str]) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let (jobs, todo) = mpsc::channel();
        let (told, hear) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("embeddb".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread().build() {
                    Ok(r) => r,
                    Err(e) => return drop(told.send(Err(e.into()))),
                };
                runtime.block_on(async {
                    match ready(&path, migrations).await {
                        Ok((db, aside)) => {
                            let _ = told.send(Ok(aside));
                            work(&db, &todo, &theirs).await;
                        }
                        Err(e) => drop(told.send(Err(e))),
                    }
                });
            })?;
        let set_aside = hear.recv().unwrap_or_else(|_| Err(stopped()))?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
            shared,
            set_aside,
        })
    }

    /// Where a broken file went, when there was one.
    pub fn set_aside(&self) -> Option<&Path> {
        self.set_aside.as_deref()
    }

    fn send(&self, job: Job) {
        if self.jobs.as_ref().is_none_or(|j| j.send(job).is_err()) {
            self.shared.failed.store(true, Ordering::Relaxed);
        }
    }

    /// `sql` may run more than once, so it must not matter if it does.
    pub fn write(&self, sql: &'static str, params: Vec<EmbedValue>) {
        self.write_all(vec![(sql, params)]);
    }

    pub fn write_all(&self, writes: Writes) {
        self.send(Job::Write(writes));
    }

    /// Other work on the disk, in turn with the writes, until it succeeds.
    pub fn also(&self, work: impl FnMut() -> io::Result<()> + Send + 'static) {
        self.send(Job::Also(Box::new(work)));
    }

    /// Hands the rows to `then` on the database's thread.
    pub fn read(
        &self,
        sql: &'static str,
        params: Vec<EmbedValue>,
        then: impl FnOnce(QueryResult) + Send + 'static,
    ) {
        self.send(Job::Read(sql, params, Box::new(then)));
    }

    /// Waits for the rows; for starting up, not for a frame.
    pub fn read_now(&self, sql: &'static str, params: Vec<EmbedValue>) -> Result<QueryResult> {
        let (told, hear) = mpsc::channel();
        self.send(Job::Ask(sql, params, told));
        hear.recv().unwrap_or_else(|_| Err(stopped()))
    }

    /// Hears whether everything asked for so far is on the disk.
    pub fn flush(&self) -> Receiver<bool> {
        let (told, hear) = mpsc::channel();
        self.send(Job::Flush(told));
        hear
    }

    /// Something is still waiting for a disk that refused it.
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// Differs once a `read` was handed over, or `failed` turned.
    pub fn changed(&self) -> i64 {
        self.shared.changed.load(Ordering::Relaxed)
    }
}

impl Drop for BackgroundDb {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn stopped() -> EmbedError {
    EmbedError::Other("the database's thread has stopped".into())
}

async fn ready(path: &Path, migrations: &[&str]) -> Result<(EmbedDb, Option<PathBuf>)> {
    // SQLite was stopped halfway through a write, and Turso cannot undo it.
    let halfway = std::fs::metadata(beside(path, "-journal")).is_ok_and(|m| m.len() > 0);
    let broken = halfway || look(path).await?;
    let aside = broken.then(|| set_aside(path)).transpose()?;
    let db = EmbedDb::open(path).await?;
    let known = db
        .query_scalar_i64(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = '_embeddb_migrations'",
            (),
        )
        .await?;
    if known > 0 && db.max_migration_version().await? >= migrations.len() as i64 {
        return Err(EmbedError::Newer);
    }
    db.migrate(migrations).await?;
    #[cfg(unix)]
    for file in [path.to_path_buf(), beside(path, "-wal")] {
        if file.exists() {
            let mine = std::os::unix::fs::PermissionsExt::from_mode(0o600);
            std::fs::set_permissions(file, mine)?;
        }
    }
    Ok((db, aside))
}

/// Whether the file is damaged. One that is merely in use is an error.
async fn look(path: &Path) -> Result<bool> {
    let checked = match EmbedDb::open(path).await {
        Ok(db) => db.query_scalar_string("PRAGMA quick_check", ()).await,
        Err(e) => Err(e),
    };
    match checked {
        Ok(said) => Ok(said != "ok"),
        Err(EmbedError::Turso(e)) if is_damage(&e) => Ok(true),
        Err(e) => Err(e),
    }
}

/// Turso has no kind of its own for some damage, and the same one for a locked file.
fn is_damage(e: &turso::Error) -> bool {
    match e {
        turso::Error::Corrupt(_) | turso::Error::NotAdb(_) => true,
        turso::Error::Error(said) => {
            let said = said.to_lowercase();
            said.contains("short read") || said.contains("encoding")
        }
        _ => false,
    }
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

/// To `<path>.unreadable`, or `.unreadable.2` and on where that is taken.
fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let mut to = beside(path, ".unreadable");
    let mut n = 2;
    const SIDECARS: [&str; 3] = ["-wal", "-shm", "-journal"];
    // A previous backup can have surviving sidecars without its main file.
    loop {
        let mut occupied = false;
        for file in std::iter::once(to.clone()).chain(SIDECARS.map(|end| beside(&to, end))) {
            match file.symlink_metadata() {
                Ok(_) => {
                    occupied = true;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        if !occupied {
            break;
        }
        to = beside(path, &format!(".unreadable.{n}"));
        n += 1;
    }
    std::fs::rename(path, &to)?;
    for end in SIDECARS {
        let from = beside(path, end);
        if from.exists() {
            std::fs::rename(from, beside(&to, end))?;
        }
    }
    Ok(to)
}

enum Task {
    Write(Writes),
    Also(Also),
}

#[derive(Default)]
struct Waiting {
    tasks: VecDeque<Task>,
    reads: VecDeque<(&'static str, Vec<EmbedValue>, Then)>,
}

async fn work(db: &EmbedDb, todo: &Receiver<Job>, shared: &Shared) {
    let mut waiting = Waiting::default();
    loop {
        let patience = if shared.failed.load(Ordering::Relaxed) {
            RETRY
        } else {
            Duration::MAX
        };
        let next = todo.recv_timeout(patience);
        let over = matches!(next, Err(RecvTimeoutError::Disconnected));
        let (mut asked, mut flushed) = (Vec::new(), Vec::new());
        for job in next.into_iter().chain(todo.try_iter()) {
            match job {
                Job::Write(w) => waiting.tasks.push_back(Task::Write(w)),
                Job::Also(f) => waiting.tasks.push_back(Task::Also(f)),
                Job::Read(sql, params, then) => waiting.reads.push_back((sql, params, then)),
                Job::Ask(sql, params, told) => asked.push((sql, params, told)),
                Job::Flush(told) => flushed.push(told),
            }
        }
        let saved = save(db, &mut waiting.tasks).await;
        for (sql, params, told) in asked {
            let _ = told.send(db.query(sql, params_from_values(params)).await);
        }
        let read = hand_over(db, &mut waiting, shared).await;
        let well = saved && read;
        if shared.failed.swap(!well, Ordering::Relaxed) == well {
            shared.changed.fetch_add(1, Ordering::Relaxed);
        }
        if saved && (over || !flushed.is_empty()) {
            let _ = db.checkpoint().await;
        }
        for told in flushed {
            let _ = told.send(saved);
        }
        if over {
            return;
        }
    }
}

/// In turn, with neighbouring writes in one transaction.
async fn save(db: &EmbedDb, tasks: &mut VecDeque<Task>) -> bool {
    while let Some(first) = tasks.front_mut() {
        let done = if let Task::Also(f) = first {
            if f().is_err() {
                return false;
            }
            1
        } else {
            let run = || {
                tasks.iter().map_while(|t| match t {
                    Task::Write(w) => Some(w),
                    Task::Also(_) => None,
                })
            };
            if write_run(db, run().flatten()).await.is_err() {
                return false;
            }
            run().count()
        };
        tasks.drain(..done);
    }
    true
}

/// Not with `begin`: once a commit fails, Turso's transaction refuses all that follows.
async fn write_run(
    db: &EmbedDb,
    all: impl Iterator<Item = &(&'static str, Vec<EmbedValue>)>,
) -> Result<()> {
    db.execute("BEGIN IMMEDIATE", ()).await?;
    let mut end = Ok(0);
    for (sql, params) in all {
        end = db.execute(sql, params_from_values(params.clone())).await;
        if end.is_err() {
            break;
        }
    }
    if end.is_ok() {
        end = db.execute("COMMIT", ()).await;
    }
    if end.is_err() {
        db.execute("ROLLBACK", ()).await.ok();
    }
    end.map(drop)
}

async fn hand_over(db: &EmbedDb, waiting: &mut Waiting, shared: &Shared) -> bool {
    while let Some((sql, params, then)) = waiting.reads.pop_front() {
        match db.query(sql, params_from_values(params.clone())).await {
            Ok(rows) => then(rows),
            Err(_) => {
                waiting.reads.push_front((sql, params, then));
                return false;
            }
        }
        shared.changed.fetch_add(1, Ordering::Relaxed);
    }
    true
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::Mutex, time::Instant};

    use super::*;

    const WAIT: Duration = Duration::from_secs(20);
    const STEPS: &[&str] =
        &["CREATE TABLE t (id INTEGER PRIMARY KEY); CREATE TABLE u (id INTEGER PRIMARY KEY)"];
    const PUT: &str = "INSERT OR REPLACE INTO t VALUES (?1)";

    fn count(db: &BackgroundDb) -> i64 {
        let rows = db.read_now("SELECT COUNT(*) FROM t", vec![]).unwrap();
        rows.rows[0].as_i64(0).unwrap()
    }

    #[test]
    fn a_refused_write_is_told_and_tried_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        let db = BackgroundDb::open(&file, STEPS).unwrap();
        let other = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let locker = other.block_on(EmbedDb::open(&file)).unwrap();
        other
            .block_on(locker.execute("BEGIN IMMEDIATE", ()))
            .unwrap();
        let asked = Instant::now();
        db.write(PUT, vec![EmbedValue::Int(1)]);
        assert!(asked.elapsed() < Duration::from_millis(500), "nobody waits");
        assert!(!db.flush().recv_timeout(WAIT).unwrap() && db.failed());
        other.block_on(locker.execute("COMMIT", ())).unwrap();
        let since = Instant::now();
        while db.failed() && since.elapsed() < WAIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!db.failed(), "tried again without being asked");
        assert_eq!(count(&db), 1);
    }

    #[test]
    fn a_transaction_turso_ended_itself_stops_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        let db = BackgroundDb::open(&file, STEPS).unwrap();
        db.write(PUT, vec![EmbedValue::Int(1)]);
        assert!(db.flush().recv_timeout(WAIT).unwrap());
        db.write_all(vec![
            (PUT, vec![EmbedValue::Int(2)]),
            ("INSERT OR ROLLBACK INTO t VALUES (1)", vec![]),
        ]);
        assert!(!db.flush().recv_timeout(WAIT).unwrap());
        assert_eq!(count(&db), 1, "both or none");
        let other = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let fixer = other.block_on(EmbedDb::open(&file)).unwrap();
        other
            .block_on(fixer.execute("DELETE FROM t WHERE id = 1", ()))
            .unwrap();
        assert!(db.flush().recv_timeout(WAIT).unwrap());
        assert_eq!(count(&db), 2);
    }

    #[test]
    fn damage_anywhere_is_noticed_and_nothing_is_lost_by_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        let db = BackgroundDb::open(&file, STEPS).unwrap();
        for i in 0..5000 {
            db.write(PUT, vec![EmbedValue::Int(i)]);
        }
        drop(db);
        let whole = fs::read(&file).unwrap();
        let mut page = whole.clone();
        let last = page.len() - 4096;
        page[last..].fill(0xAA);
        let mut encoding = whole.clone();
        encoding[56..60].fill(9);
        for (n, bytes) in [&whole[..whole.len() / 2 + 100], &page, &encoding]
            .iter()
            .enumerate()
        {
            fs::write(&file, bytes).unwrap();
            let db = BackgroundDb::open(&file, STEPS).unwrap();
            let aside = db.set_aside().unwrap_or_else(|| panic!("damage {n}"));
            assert_eq!(&fs::read(aside).unwrap(), bytes);
            assert_eq!(count(&db), 0);
        }
        fs::write(&file, &whole).unwrap();
        fs::write(dir.path().join("a.db-journal"), "half a write").unwrap();
        let db = BackgroundDb::open(&file, STEPS).unwrap();
        assert!(beside(db.set_aside().unwrap(), "-journal").exists());
    }

    #[test]
    fn a_file_in_use_is_no_damage() {
        let locked = "Locking error: Failed locking file 'a.db'. File is locked by another process";
        assert!(!is_damage(&turso::Error::Error(locked.into())));
        assert!(!is_damage(&turso::Error::Busy("database is locked".into())));
    }

    #[test]
    fn dropping_it_saves_what_is_queued() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        let db = BackgroundDb::open(&file, STEPS).unwrap();
        for i in 0..500 {
            db.write(PUT, vec![EmbedValue::Int(i)]);
        }
        drop(db);
        assert_eq!(count(&BackgroundDb::open(&file, STEPS).unwrap()), 500);
    }

    #[test]
    fn recovery_preserves_orphaned_backup_sidecars() {
        for suffix in ["-wal", "-shm", "-journal"] {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("a.db");
            let orphan = beside(&beside(&file, ".unreadable"), suffix);
            fs::write(&orphan, "previous").unwrap();
            fs::write(&file, "damaged").unwrap();
            fs::write(beside(&file, suffix), "current").unwrap();
            let saved = super::set_aside(&file).unwrap();
            assert_eq!(saved, beside(&file, ".unreadable.2"));
            assert_eq!(fs::read_to_string(orphan).unwrap(), "previous");
            assert_eq!(fs::read_to_string(&saved).unwrap(), "damaged");
            assert_eq!(
                fs::read_to_string(beside(&saved, suffix)).unwrap(),
                "current"
            );
        }
    }

    #[test]
    fn broken_files_are_set_aside_and_a_newer_one_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.db");
        for (junk, name) in [("one ", "a.db.unreadable"), ("two ", "a.db.unreadable.2")] {
            fs::write(&file, junk.repeat(2000)).unwrap();
            let db = BackgroundDb::open(&file, STEPS).unwrap();
            let aside = dir.path().join(name);
            assert_eq!(db.set_aside(), Some(aside.as_path()));
            assert!(fs::read_to_string(aside).unwrap().starts_with(junk));
        }
        assert!(matches!(
            BackgroundDb::open(&file, &[]),
            Err(EmbedError::Newer)
        ));
        assert!(
            BackgroundDb::open(&file, STEPS)
                .unwrap()
                .set_aside()
                .is_none()
        );
    }

    #[test]
    fn other_work_keeps_its_turn_until_it_succeeds() {
        let dir = tempfile::tempdir().unwrap();
        let db = BackgroundDb::open(dir.path().join("a.db"), STEPS).unwrap();
        let done = Arc::new(Mutex::new(Vec::new()));
        let (one, two, mut tries) = (done.clone(), done.clone(), 0);
        db.also(move || {
            tries += 1;
            if tries < 2 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            one.lock().unwrap().push(1);
            Ok(())
        });
        db.also(move || {
            two.lock().unwrap().push(2);
            Ok(())
        });
        let since = Instant::now();
        while done.lock().unwrap().len() < 2 && since.elapsed() < WAIT {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(*done.lock().unwrap(), [1, 2]);
    }

    #[test]
    fn a_read_is_handed_over_and_told() {
        let dir = tempfile::tempdir().unwrap();
        let db = BackgroundDb::open(dir.path().join("a.db"), STEPS).unwrap();
        let before = db.changed();
        db.write(PUT, vec![EmbedValue::Int(7)]);
        let (told, hear) = mpsc::channel();
        db.read("SELECT id FROM t", vec![], move |r| {
            let _ = told.send(r.rows[0].as_i64(0));
        });
        assert_eq!(hear.recv_timeout(WAIT).unwrap(), Some(7));
        db.flush().recv_timeout(WAIT).unwrap();
        assert!(db.changed() > before);
    }
}
