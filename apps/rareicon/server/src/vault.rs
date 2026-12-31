//! What outlives the process: `docs/plans/rareicon-persistence`.
//!
//! A system puts a record as its state changes and carries on. Nothing here
//! touches a disk on a tick: changes wait in the [`Vault`] and go to the
//! [`Shelf`] in one batch every [`FLUSH_EVERY`], and a shelf that stores them
//! anywhere slow does so on a thread of its own.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;

#[cfg(feature = "sqlite")]
mod export;
#[cfg(feature = "sqlite")]
mod sqlite;
#[cfg(feature = "sqlite")]
pub use export::{Unsent, clear, send};
#[cfg(feature = "sqlite")]
pub use sqlite::{Ground, Refused, Sqlite, export, ground};

/// The most a crash can lose.
const FLUSH_EVERY: Duration = Duration::from_secs(5);

/// One saved thing. `version` is the format of `body`: a reader that does not
/// know it leaves the record alone rather than dropping it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub scope: String,
    pub key: String,
    pub version: u32,
    pub body: Vec<u8>,
}

/// Scope, then key.
type Place = (String, String);

/// Format, then body.
type Written = (u32, Vec<u8>);

/// `None` deletes.
pub type Change = (String, String, Option<Written>);

pub trait Shelf: Send + Sync + 'static {
    /// All or none of it, and never a wait on the disk.
    fn write(&self, changes: Vec<Change>);
    /// Blocks. Startup only: before the world opens.
    fn read(&self, scope: &str) -> Vec<Record>;
    /// Blocks until everything written so far is kept.
    fn close(&self) {}
    /// Whether another world has taken this shelf over.
    fn lost(&self) -> bool {
        false
    }
    /// Blocks. A copy of everything kept so far, beside it and named for
    /// `why`, made before any later write; `None` where nothing was made.
    fn copy_beside(&self, why: &str) -> Option<String> {
        let _ = why;
        None
    }
}

/// Gone with the process: tests, and a host nobody has asked to save.
#[derive(Default)]
pub struct Memory(Mutex<BTreeMap<Place, Written>>, Mutex<Vec<String>>);

impl Memory {
    /// What each [`Shelf::copy_beside`] was asked for.
    pub fn copies(&self) -> Vec<String> {
        self.1
            .lock()
            .expect("nothing panics holding the shelf")
            .clone()
    }
}

impl Shelf for Memory {
    fn write(&self, changes: Vec<Change>) {
        let mut kept = self.0.lock().expect("nothing panics holding the shelf");
        for (scope, key, change) in changes {
            match change {
                Some(record) => kept.insert((scope, key), record),
                None => kept.remove(&(scope, key)),
            };
        }
    }

    fn read(&self, scope: &str) -> Vec<Record> {
        let kept = self.0.lock().expect("nothing panics holding the shelf");
        kept.iter()
            .filter(|((held, _), _)| held == scope)
            .map(|((scope, key), (version, body))| Record {
                scope: scope.clone(),
                key: key.clone(),
                version: *version,
                body: body.clone(),
            })
            .collect()
    }

    fn copy_beside(&self, why: &str) -> Option<String> {
        let mut copies = self.1.lock().expect("nothing panics holding the shelf");
        copies.push(why.to_owned());
        Some(why.to_owned())
    }
}

#[derive(Resource)]
pub struct Vault {
    shelf: Arc<dyn Shelf>,
    /// By key, so a thing changed every tick is written once a flush.
    pub(crate) waiting: HashMap<Place, Option<Written>>,
    /// Rows this build cannot read, which it must not write over.
    held: HashSet<Place>,
    copied: bool,
}

impl Default for Vault {
    fn default() -> Self {
        Self::new(Arc::new(Memory::default()))
    }
}

impl Vault {
    pub fn new(shelf: Arc<dyn Shelf>) -> Self {
        Self {
            shelf,
            waiting: HashMap::new(),
            held: HashSet::new(),
            copied: false,
        }
    }

    pub fn put(&mut self, scope: &str, key: &str, version: u32, body: Vec<u8>) {
        self.change(scope, key, Some((version, body)));
    }

    pub fn delete(&mut self, scope: &str, key: &str) {
        self.change(scope, key, None);
    }

    /// Nothing is written to this row again in this process.
    pub fn hold(&mut self, scope: &str, key: &str) {
        self.held.insert((scope.to_owned(), key.to_owned()));
    }

    /// Once a process, before anything is written: the file as an older build
    /// left it, to go back to.
    pub fn copy_before_changing(&mut self, why: &str) {
        if std::mem::replace(&mut self.copied, true) {
            return;
        }
        match self.shelf.copy_beside(why) {
            Some(copy) => warn!("rows older than this build are in the save; copied to {copy}"),
            None => warn!("rows older than this build are in the save, and no copy was made"),
        }
    }

    fn change(&mut self, scope: &str, key: &str, change: Option<Written>) {
        let place = (scope.to_owned(), key.to_owned());
        if !self.held.contains(&place) {
            self.waiting.insert(place, change);
        }
    }

    /// Blocks. Startup only: before the world opens.
    pub fn load(&self, scope: &str) -> Vec<Record> {
        self.shelf.read(scope)
    }

    pub(crate) fn flush(&mut self) {
        if self.waiting.is_empty() {
            return;
        }
        let changes = self
            .waiting
            .drain()
            .map(|((scope, key), change)| (scope, key, change))
            .collect();
        self.shelf.write(changes);
    }
}

/// Whatever saves on a timer runs ahead of this.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Flushing;

pub struct VaultPlugin;

impl Plugin for VaultPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Vault>().add_systems(
            Last,
            (flush_in_time, close_on_exit).chain().in_set(Flushing),
        );
    }
}

/// A world that has lost its shelf leaves: it would play on with nothing kept.
fn flush_in_time(
    time: Res<Time>,
    mut since: Local<Duration>,
    mut vault: ResMut<Vault>,
    mut exit: MessageWriter<AppExit>,
) {
    *since += time.delta();
    if *since >= FLUSH_EVERY {
        *since = Duration::ZERO;
        vault.flush();
        if vault.shelf.lost() {
            error!("another world holds the save; leaving");
            exit.write(AppExit::error());
        }
    }
}

fn close_on_exit(mut exits: MessageReader<AppExit>, mut vault: ResMut<Vault>) {
    if exits.read().next().is_some() {
        vault.flush();
        vault.shelf.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(shelf: &Arc<Memory>) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Vault::new(shelf.clone()))
            .add_plugins(VaultPlugin);
        app
    }

    #[test]
    fn what_was_put_is_there_for_the_next_process() {
        let shelf = Arc::new(Memory::default());
        let mut app = opened(&shelf);
        app.world_mut()
            .resource_mut::<Vault>()
            .put("player", "ash", 1, vec![7]);
        app.world_mut().write_message(AppExit::Success);
        app.update();
        drop(app);

        let again = opened(&shelf);
        let found = again.world().resource::<Vault>().load("player");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].version, found[0].body.as_slice()), (1, &[7][..]));
    }

    #[test]
    fn nothing_waits_on_a_flush_that_has_not_come() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put("player", "ash", 1, vec![7]);
        assert!(vault.load("player").is_empty());
    }

    #[test]
    fn the_last_change_to_a_key_is_the_one_kept() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put("player", "ash", 1, vec![1]);
        vault.put("player", "ash", 1, vec![2]);
        vault.put("player", "bryn", 1, vec![3]);
        vault.delete("player", "bryn");
        vault.flush();

        let found = vault.load("player");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].body, vec![2]);
    }

    #[test]
    fn a_scope_reads_only_its_own() {
        let shelf = Arc::new(Memory::default());
        let mut vault = Vault::new(shelf.clone());
        vault.put("player", "ash", 1, vec![1]);
        vault.put("ground", "ash", 1, vec![2]);
        vault.flush();
        assert_eq!(vault.load("ground")[0].body, vec![2]);
    }
}
