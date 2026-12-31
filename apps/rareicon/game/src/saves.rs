//! Where a world played alone is kept between runs: a SQLite file a slot,
//! under the OS's local data directory, opened by the in-process server's
//! vault as the deployed server opens its own.
//!
//! The live file is local: a database with a journal beside it is no file to
//! copy between machines mid-write. What travels is a snapshot, one file
//! written whole as a world closes cleanly, under the OS's roaming data
//! directory where Steam Auto-Cloud picks up `*.rsave` and nothing else.
//!
//! Native only. A browser has no file to keep a world in, and a signed-in
//! player there keeps their character in the realm instead.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use rareicon_server::vault::{Change, Ground, Record, Refused, Shelf, Sqlite, export};

pub const SLOTS: [&str; 3] = ["world-1", "world-2", "world-3"];

/// The slot the menu opened for the world about to be hosted, opened there so
/// a slot that cannot be is said on the menu rather than played unkept.
#[derive(Resource, Clone)]
pub struct Opened(pub Arc<dyn Shelf>);

/// A slot that holds a world, when it was last played, and the land it was
/// made on where it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub slot: &'static str,
    pub played: SystemTime,
    pub ground: Option<Ground>,
}

/// The land a world hosted now is made on.
pub fn ground() -> Ground {
    Ground {
        seed: rareicon_world::realm::current().seed,
        generation: rareicon_world::realm::GENERATION,
    }
}

#[derive(Debug)]
pub enum Unopened {
    /// Another game on this machine is playing it.
    Held,
    /// Written by a newer build: this one must not write over what it cannot
    /// read.
    Newer,
    /// Made on other land: another seed, or a world-gen this build does not
    /// build.
    Elsewhere(Ground),
    Broken(String),
}

impl std::fmt::Display for Unopened {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Unopened::Held => write!(f, "another game is playing it"),
            Unopened::Newer => write!(f, "a newer build saved it"),
            Unopened::Elsewhere(made) => write!(
                f,
                "it was made on seed {:#x}, world-gen {}",
                made.seed, made.generation
            ),
            Unopened::Broken(fault) => write!(f, "{fault}"),
        }
    }
}

fn broken(fault: impl std::fmt::Display) -> Unopened {
    Unopened::Broken(fault.to_string())
}

/// The slots of one install.
#[derive(Debug, Clone)]
pub struct Saves {
    dir: PathBuf,
    /// Where the snapshots go, per player: two Steam accounts on one machine
    /// are two sets of worlds in the cloud.
    snapshots: PathBuf,
}

impl Saves {
    /// `steam` is the player's SteamID, where there is one.
    pub fn here(steam: Option<u64>) -> Option<Self> {
        // A test's world is never the player's own.
        if cfg!(test) {
            return None;
        }
        let dir = dirs::data_local_dir()?.join("rareicon").join("worlds");
        let whose = steam.map_or_else(|| "local".to_owned(), |id| id.to_string());
        let snapshots = dirs::data_dir()?.join("rareicon").join("saves").join(whose);
        Some(Self { dir, snapshots })
    }

    #[cfg(test)]
    pub fn at(dir: PathBuf) -> Self {
        Self {
            snapshots: dir.join("saves"),
            dir: dir.join("worlds"),
        }
    }

    fn live(&self, slot: &str) -> PathBuf {
        self.dir.join(format!("{slot}.db"))
    }

    fn snapshot(&self, slot: &str) -> PathBuf {
        self.snapshots.join(format!("{slot}.rsave"))
    }

    /// Newest first.
    pub fn kept(&self) -> Vec<Kept> {
        let mut kept: Vec<Kept> = SLOTS
            .iter()
            .filter_map(|slot| {
                let live = touched(&self.live(slot));
                let snapshot = written(&self.snapshot(slot));
                let played = live.max(snapshot)?;
                let newer = if live >= snapshot {
                    self.live(slot)
                } else {
                    self.snapshot(slot)
                };
                let ground = rareicon_server::vault::ground(&newer).unwrap_or_else(|fault| {
                    warn!("{slot} did not say what land it was made on: {fault}");
                    None
                });
                Some(Kept {
                    slot,
                    played,
                    ground,
                })
            })
            .collect();
        kept.sort_by_key(|kept| std::cmp::Reverse(kept.played));
        kept
    }

    /// The slot a run that raised no menu plays: the last one played.
    pub fn last(&self) -> &'static str {
        self.kept().first().map_or(SLOTS[0], |kept| kept.slot)
    }

    /// The slot's lock. The lock, not the lease, is what tells a game still
    /// running from one that crashed: the OS lets go of it with the process.
    fn lock(&self, slot: &str) -> Result<File, Unopened> {
        fs::create_dir_all(&self.dir).map_err(broken)?;
        let lock = File::create(self.dir.join(format!("{slot}.lock"))).map_err(broken)?;
        match lock.try_lock() {
            Ok(()) => Ok(lock),
            Err(TryLockError::WouldBlock) => Err(Unopened::Held),
            Err(TryLockError::Error(fault)) => Err(broken(fault)),
        }
    }

    /// Refuses a world made on other land than `ground`.
    pub fn open(&self, slot: &str, ground: Ground) -> Result<Arc<dyn Shelf>, Unopened> {
        let lock = self.lock(slot)?;
        self.restore(slot).map_err(broken)?;
        let db = Sqlite::open_on(
            &self.live(slot),
            &self.owner()?,
            Duration::ZERO,
            Some(ground),
        )
        .map_err(|refused| match refused {
            Refused::Held(_) => Unopened::Held,
            Refused::Newer(_) => Unopened::Newer,
            Refused::Ground(made) => Unopened::Elsewhere(made),
            Refused::Sqlite(fault) => broken(fault),
        })?;
        Ok(Arc::new(Locked {
            db,
            live: self.live(slot),
            snapshot: self.snapshot(slot),
            _lock: lock,
        }))
    }

    /// Everything of the world in `slot`, snapshot and all: a new world there.
    /// Held while it is wiped, so a game still playing it is not emptied.
    pub fn wipe(&self, slot: &str) -> Result<(), Unopened> {
        let _lock = self.lock(slot)?;
        for journal in journals(&self.live(slot)) {
            remove(&journal).map_err(broken)?;
        }
        remove(&self.snapshot(slot)).map_err(broken)
    }

    /// The snapshot over the live file, where it is the newer: a world played
    /// last on another machine, or a live file lost. A live file newer than
    /// the snapshot is a crash's, whose last changes the snapshot never saw.
    fn restore(&self, slot: &str) -> std::io::Result<()> {
        let (live, snapshot) = (self.live(slot), self.snapshot(slot));
        let Some(taken) = written(&snapshot) else {
            return Ok(());
        };
        if touched(&live).is_some_and(|played| played >= taken) {
            return Ok(());
        }
        info!("{slot} is restored from its snapshot");
        for journal in journals(&live) {
            remove(&journal)?;
        }
        let part = live.with_extension("db-part");
        fs::copy(&snapshot, &part)?;
        fs::rename(&part, &live)?;
        File::options().write(true).open(&live)?.set_modified(taken)
    }

    /// Who this install is to a save's lease. Not the process, whose number a
    /// crash takes with it: the next run would wait the lease out on a world
    /// nobody is playing.
    fn owner(&self) -> Result<String, Unopened> {
        let path = self.dir.join("owner");
        if let Ok(owner) = fs::read_to_string(&path)
            && !owner.trim().is_empty()
        {
            return Ok(owner.trim().to_owned());
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        let owner = format!("install-{:x}", now ^ u128::from(std::process::id()));
        fs::write(&path, &owner).map_err(broken)?;
        Ok(owner)
    }
}

fn written(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

/// When a file and its journal were last written to: a world that crashed
/// left its last changes in the journal alone.
fn touched(live: &Path) -> Option<SystemTime> {
    let db = written(live)?;
    let wal = written(&live.with_extension("db-wal"));
    Some(wal.map_or(db, |wal| wal.max(db)))
}

fn journals(live: &Path) -> [PathBuf; 3] {
    ["db", "db-wal", "db-shm"].map(|extension| live.with_extension(extension))
}

fn remove(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Err(fault) if fault.kind() != std::io::ErrorKind::NotFound => Err(fault),
        _ => Ok(()),
    }
}

/// Written beside it and renamed over it, so a snapshot is whole or is the
/// last one: Steam may upload it at any moment after the game exits. The live
/// file is stamped with its time, so the next run finds neither the newer.
fn take_snapshot(live: &Path, snapshot: &Path) -> Result<(), String> {
    let dir = snapshot.parent().ok_or("a snapshot has a directory")?;
    fs::create_dir_all(dir).map_err(|fault| fault.to_string())?;
    // Not `.rsave`: the cloud takes only finished snapshots.
    let part = snapshot.with_extension("rsave-part");
    export(live, &part).map_err(|fault| fault.to_string())?;
    fs::rename(&part, snapshot).map_err(|fault| fault.to_string())?;
    let taken = written(snapshot).ok_or("the snapshot is there")?;
    File::options()
        .write(true)
        .open(live)
        .and_then(|file| file.set_modified(taken))
        .map_err(|fault| fault.to_string())
}

/// The shelf and the lock that keeps a second game off it, let go together.
struct Locked {
    db: Sqlite,
    live: PathBuf,
    snapshot: PathBuf,
    _lock: File,
}

impl Shelf for Locked {
    fn write(&self, changes: Vec<Change>) {
        self.db.write(changes);
    }

    fn read(&self, scope: &str) -> Vec<Record> {
        self.db.read(scope)
    }

    /// A world that lost its lease to another is not the world to carry
    /// anywhere.
    fn close(&self) {
        self.db.close();
        if self.db.lost() {
            return;
        }
        if let Err(fault) = take_snapshot(&self.live, &self.snapshot) {
            error!("the world was kept but no snapshot of it was taken: {fault}");
        }
    }

    fn lost(&self) -> bool {
        self.db.lost()
    }

    fn copy_beside(&self, why: &str) -> Option<String> {
        self.db.copy_beside(why)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Place(pub(crate) PathBuf);

    impl Place {
        pub(crate) fn new(named: &str) -> Self {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            let dir = std::env::temp_dir().join(format!(
                "rareicon-saves-{named}-{}-{now}",
                std::process::id()
            ));
            Self(dir)
        }

        pub(crate) fn saves(&self) -> Saves {
            Saves::at(self.0.clone())
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(key: &str, body: u8) -> Change {
        ("player".into(), key.into(), Some((1, vec![body])))
    }

    #[test]
    fn a_world_is_there_after_a_restart() {
        let place = Place::new("restart");
        let saves = place.saves();
        assert!(saves.kept().is_empty());

        let shelf = saves.open("world-2", ground()).expect("a new slot opens");
        shelf.write(vec![put("ash", 7)]);
        shelf.close();
        drop(shelf);

        assert_eq!(
            saves.kept().iter().map(|k| k.slot).collect::<Vec<_>>(),
            ["world-2"]
        );
        assert_eq!(saves.last(), "world-2");
        let again = saves
            .open("world-2", ground())
            .expect("the slot was let go");
        let found = again.read("player");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].key.as_str(), found[0].body[0]), ("ash", 7));
    }

    #[test]
    fn a_crash_leaves_the_slot_to_the_next_run_and_a_running_game_does_not() {
        let place = Place::new("crash");
        let saves = place.saves();
        let running = saves.open("world-1", ground()).expect("a new slot opens");
        assert!(matches!(
            saves.open("world-1", ground()),
            Err(Unopened::Held)
        ));
        assert!(saves.open("world-3", ground()).is_ok());
        running.close();
        drop(running);

        // What a crash leaves: the lease still held by this install, and no
        // lock, which went with the process.
        let owner = saves.owner().expect("the owner was written");
        let crashed = Sqlite::open(&saves.live("world-1"), &owner, Duration::ZERO)
            .expect("the slot was let go");
        std::mem::forget(crashed);
        assert!(
            saves.open("world-1", ground()).is_ok(),
            "the next run waited on a dead one"
        );
    }

    fn worlds_on(saves: &Saves, slot: &str) -> Vec<u8> {
        let shelf = saves.open(slot, ground()).expect("the slot opens");
        let found = shelf.read("player");
        shelf.close();
        found.into_iter().map(|record| record.body[0]).collect()
    }

    fn keep(saves: &Saves, slot: &str, body: u8) {
        let shelf = saves.open(slot, ground()).expect("the slot opens");
        shelf.write(vec![put("ash", body)]);
        shelf.close();
    }

    #[test]
    fn a_world_lost_here_comes_back_from_its_snapshot() {
        let place = Place::new("restore");
        let saves = place.saves();
        keep(&saves, "world-1", 7);
        for journal in journals(&saves.live("world-1")) {
            remove(&journal).expect("the live file goes");
        }
        assert_eq!(saves.last(), "world-1", "a snapshot alone is a world");
        assert_eq!(worlds_on(&saves, "world-1"), [7]);
    }

    #[test]
    fn only_finished_snapshots_are_left_for_the_cloud() {
        let place = Place::new("cloud");
        let saves = place.saves();
        keep(&saves, "world-1", 7);
        keep(&saves, "world-3", 8);
        let taken = written(&saves.snapshot("world-1"));
        assert_eq!(saves.kept().len(), 2);
        assert_eq!(
            written(&saves.snapshot("world-1")),
            taken,
            "a look is no write"
        );
        let mut left: Vec<String> = fs::read_dir(&saves.snapshots)
            .expect("the snapshots are there")
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["world-1.rsave", "world-3.rsave"]);
    }

    fn stamp(path: &Path, at: SystemTime) {
        File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(at))
            .expect("the file can be stamped");
    }

    #[test]
    fn the_newer_of_the_snapshot_and_the_live_file_is_played() {
        let place = Place::new("newer");
        let saves = place.saves();
        keep(&saves, "world-1", 7);
        let snapshot = fs::read(saves.snapshot("world-1")).expect("a snapshot was taken");

        // Played on, and crashed: the live file is newer than its snapshot.
        let shelf = saves.open("world-1", ground()).expect("the slot opens");
        shelf.write(vec![put("ash", 8)]);
        shelf.close();
        drop(shelf);
        fs::write(saves.snapshot("world-1"), &snapshot).expect("the old snapshot is back");
        let now = SystemTime::now();
        stamp(&saves.snapshot("world-1"), now - Duration::from_secs(60));
        stamp(&saves.live("world-1"), now);
        assert_eq!(worlds_on(&saves, "world-1"), [8]);

        // Played since on another machine: the snapshot is the newer.
        fs::write(saves.snapshot("world-1"), &snapshot).expect("the snapshot is back");
        stamp(&saves.live("world-1"), now - Duration::from_secs(60));
        stamp(&saves.snapshot("world-1"), now);
        assert_eq!(worlds_on(&saves, "world-1"), [7]);
    }

    #[test]
    fn a_world_says_its_land_and_opens_on_no_other() {
        let place = Place::new("ground");
        let saves = place.saves();
        keep(&saves, "world-1", 7);
        assert_eq!(saves.kept()[0].ground, Some(ground()));

        let elsewhere = Ground {
            seed: ground().seed ^ 1,
            ..ground()
        };
        assert!(matches!(
            saves.open("world-1", elsewhere),
            Err(Unopened::Elsewhere(made)) if made == ground()
        ));
        let regenerated = Ground {
            generation: ground().generation + 1,
            ..ground()
        };
        assert!(matches!(
            saves.open("world-1", regenerated),
            Err(Unopened::Elsewhere(_))
        ));
        assert_eq!(worlds_on(&saves, "world-1"), [7], "a refusal let it go");
    }

    #[test]
    fn a_world_lost_here_says_its_land_from_its_snapshot() {
        let place = Place::new("ground-snapshot");
        let saves = place.saves();
        keep(&saves, "world-2", 7);
        for journal in journals(&saves.live("world-2")) {
            remove(&journal).expect("the live file goes");
        }
        assert_eq!(saves.kept()[0].ground, Some(ground()));
    }

    #[test]
    fn a_wiped_slot_is_empty_and_its_snapshot_gone() {
        let place = Place::new("wipe");
        let saves = place.saves();
        keep(&saves, "world-2", 7);
        saves.wipe("world-2").expect("the slot empties");
        assert!(saves.kept().is_empty());
        assert!(worlds_on(&saves, "world-2").is_empty());
    }

    #[test]
    fn a_slot_a_running_game_holds_is_not_wiped() {
        let place = Place::new("wipe-held");
        let saves = place.saves();
        keep(&saves, "world-2", 7);
        let running = saves.open("world-2", ground()).expect("it opens");
        assert!(matches!(saves.wipe("world-2"), Err(Unopened::Held)));
        running.close();
        drop(running);
        assert_eq!(worlds_on(&saves, "world-2"), [7]);
    }
}
