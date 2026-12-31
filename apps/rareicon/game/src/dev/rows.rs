//! The workspace's `docs` rows as assets of a `dev` build: a saved row's table
//! is read again by the generator's own reader and swapped in.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use bevy::asset::io::{AssetSourceBuilder, AssetSourceId, Reader};
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;
use bevy::tasks::futures_lite::future::{block_on, poll_once};
use bevy_tasker::SpawnedTask;

use crate::museum::panel::Refused;

/// Where `docs://` paths are read from.
pub const SOURCE: &str = "docs";

/// A row's text, held so its file is watched; the registry reads it again itself.
#[derive(Asset, TypePath)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "held for the watch; the table is read from disk")
)]
pub struct RowText(pub String);

/// Rows of these files' stems were read again and swapped in.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct Swapped(pub Vec<String>);

/// The tree `docs://` is rooted at.
#[derive(Resource, Debug, Clone)]
pub struct Docs(pub PathBuf);

/// Must run before `DefaultPlugins`, as `pack::install` must.
pub fn install(app: &mut App) {
    install_at(
        app,
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs"),
    );
}

fn install_at(app: &mut App, root: &Path) {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    app.register_asset_source(
        AssetSourceId::from(SOURCE),
        AssetSourceBuilder::platform_default(&root.to_string_lossy(), None),
    );
    app.insert_resource(Docs(root));
}

pub struct RowsPlugin;

impl Plugin for RowsPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<RowText>()
            .init_asset_loader::<RowLoader>()
            .add_message::<Swapped>()
            .init_resource::<Rows>()
            .add_systems(Startup, hold)
            .add_systems(Update, read);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Table {
    Npc,
    Item,
    Habitat,
    Ground,
    Map,
}

impl Table {
    const ALL: [Table; 5] = [
        Table::Npc,
        Table::Item,
        Table::Habitat,
        Table::Ground,
        Table::Map,
    ];

    pub fn dir(self) -> &'static str {
        match self {
            Table::Npc => "npcdb",
            Table::Item => "itemdb",
            Table::Habitat => "habitatdb",
            Table::Ground => "grounddb",
            Table::Map => "mapdb",
        }
    }

    /// Read as `registry-gen` reads it and swapped in; a refused row keeps the
    /// last table.
    pub fn swap(self, docs: &Path) -> Result<(), String> {
        let fault = |fault: kbve_registry::Fault| fault.to_string();
        let at = docs.join(self.dir());
        match self {
            Table::Npc => {
                rareicon_world::art::swap(&kbve_registry::npcdb::read(&at).map_err(fault)?)
            }
            Table::Item => {
                rareicon_world::items::swap(kbve_registry::itemdb::read(&at).map_err(fault)?);
                Ok(())
            }
            Table::Habitat => {
                rareicon_world::habitat::swap(kbve_registry::habitatdb::read(&at).map_err(fault)?);
                Ok(())
            }
            Table::Ground => {
                rareicon_world::ground::swap(kbve_registry::grounddb::read(&at).map_err(fault)?);
                Ok(())
            }
            Table::Map => {
                let items =
                    kbve_registry::itemdb::read(&docs.join(Table::Item.dir())).map_err(fault)?;
                let mut map = kbve_registry::mapdb::read(&at).map_err(fault)?;
                kbve_registry::place::lay_tails(&items, &mut map).map_err(fault)?;
                rareicon_world::settlement::swap(map);
                Ok(())
            }
        }
    }
}

type Read = Vec<(Table, BTreeSet<String>, Result<(), String>)>;

#[derive(Resource, Default)]
struct Rows {
    held: HashMap<AssetId<RowText>, (Table, String)>,
    handles: Vec<Handle<RowText>>,
    saved: BTreeMap<Table, BTreeSet<String>>,
    /// Stems of a refused read, named with the next swap of their table.
    unswapped: BTreeMap<Table, BTreeSet<String>>,
    reading: Option<SpawnedTask<Read>>,
}

/// Every `.mdx` under `dir`, as paths below `docs`.
fn rows_under(docs: &Path, dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    for path in listing.flatten().map(|entry| entry.path()) {
        if path.is_dir() {
            rows_under(docs, &path, found);
        } else if path.extension().is_some_and(|ext| ext == "mdx")
            && let Ok(below) = path.strip_prefix(docs)
        {
            found.push(below.to_path_buf());
        }
    }
}

fn hold(docs: Option<Res<Docs>>, server: Res<AssetServer>, mut rows: ResMut<Rows>) {
    let Some(docs) = docs else {
        return;
    };
    for table in Table::ALL {
        let mut found = Vec::new();
        rows_under(&docs.0, &docs.0.join(table.dir()), &mut found);
        for path in found {
            let Some(stem) = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
            else {
                continue;
            };
            let below = path
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let handle: Handle<RowText> = server.load(format!("{SOURCE}://{below}"));
            rows.held.insert(handle.id(), (table, stem));
            rows.handles.push(handle);
        }
    }
    info!(
        "rows: watching {} rows under {}",
        rows.handles.len(),
        docs.0.display()
    );
}

/// One read in flight at a time: saves landing while it runs are read
/// together after it.
fn read(
    docs: Option<Res<Docs>>,
    mut events: MessageReader<AssetEvent<RowText>>,
    mut rows: ResMut<Rows>,
    mut swapped: MessageWriter<Swapped>,
    mut refused: Option<ResMut<Refused>>,
) {
    let rows = &mut *rows;
    for event in events.read() {
        if let AssetEvent::Modified { id } = event
            && let Some((table, stem)) = rows.held.get(id)
        {
            rows.saved.entry(*table).or_default().insert(stem.clone());
        }
    }

    if let Some(task) = rows.reading.as_mut() {
        let Some(read) = block_on(poll_once(task)) else {
            return;
        };
        rows.reading = None;
        let stems = land(read, &mut rows.unswapped, refused.as_deref_mut());
        if !stems.is_empty() {
            swapped.write(Swapped(stems));
        }
    }

    let Some(docs) = docs else {
        return;
    };
    if rows.saved.is_empty() {
        return;
    }
    let saved = std::mem::take(&mut rows.saved);
    let docs = docs.0.clone();
    rows.reading = Some(bevy_tasker::spawn(async move {
        saved
            .into_iter()
            .map(|(table, stems)| {
                let done = table.swap(&docs);
                (table, stems, done)
            })
            .collect::<Read>()
    }));
}

/// The stems a finished read swapped, with those its tables refused before.
fn land(
    read: Read,
    unswapped: &mut BTreeMap<Table, BTreeSet<String>>,
    mut refused: Option<&mut Refused>,
) -> Vec<String> {
    let mut stems = Vec::new();
    for (table, mut saved, done) in read {
        match done {
            Ok(()) => {
                info!("rows: {} read again for {saved:?}", table.dir());
                if let Some(refused) = refused.as_mut() {
                    refused.0.remove(table.dir());
                }
                saved.extend(unswapped.remove(&table).unwrap_or_default());
                stems.extend(saved);
            }
            Err(fault) => {
                warn!("rows: {} kept as it was: {fault}", table.dir());
                if let Some(refused) = refused.as_mut() {
                    refused.0.insert(table.dir(), fault);
                }
                unswapped.entry(table).or_default().extend(saved);
            }
        }
    }
    stems
}

#[derive(Default, TypePath)]
struct RowLoader;

impl AssetLoader for RowLoader {
    type Asset = RowText;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &(),
        _context: &mut LoadContext<'_>,
    ) -> Result<RowText, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        String::from_utf8(bytes)
            .map(RowText)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    }

    fn extensions(&self) -> &[&str] {
        &["mdx"]
    }
}

#[cfg(test)]
mod tests {
    use rareicon_world::sheet::NpcId;

    use super::*;

    fn real() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs")
    }

    /// A copy of `docs/npcdb` in a tree laid out as the workspace is, the
    /// other tables and `apps` linked, so no test writes a real row.
    fn copied(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("rareicon-rows-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let docs = root.join("docs");
        std::fs::create_dir_all(docs.join("npcdb")).unwrap();
        std::os::unix::fs::symlink(real().join("../apps"), root.join("apps")).unwrap();
        for entry in std::fs::read_dir(real()).unwrap().flatten() {
            if entry.file_name() != "npcdb" {
                std::os::unix::fs::symlink(entry.path(), docs.join(entry.file_name())).unwrap();
            }
        }
        for entry in std::fs::read_dir(real().join("npcdb")).unwrap().flatten() {
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), docs.join("npcdb").join(entry.file_name())).unwrap();
            }
        }
        docs
    }

    /// `minion` filed again under `stem`, with its id's last character changed
    /// so it is not the same row twice.
    fn another_minion(docs: &Path, stem: &str) -> String {
        let golem = std::fs::read_to_string(docs.join("npcdb/minion.mdx")).unwrap();
        let id = golem
            .lines()
            .find_map(|line| line.strip_prefix("id: "))
            .expect("the row has an id")
            .trim_matches(['"', '\'']);
        let last = id.chars().last().unwrap();
        let other = format!(
            "{}{}",
            &id[..id.len() - 1],
            if last == 'Z' { 'Y' } else { 'Z' }
        );
        let row = golem
            .replace(id, &other)
            .replace("ref: minion", &format!("ref: {stem}"))
            .replace("ref: 'minion'", &format!("ref: {stem}"))
            .replace("ref: \"minion\"", &format!("ref: {stem}"));
        assert!(row.contains(stem), "the row's ref is written another way");
        row
    }

    #[test]
    fn a_refused_reads_stems_are_named_when_its_table_swaps() {
        let stems = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<BTreeSet<_>>();
        let mut unswapped = BTreeMap::new();
        let mut refused = Refused::default();

        let first = vec![(
            Table::Npc,
            stems(&["minion", "other"]),
            Err("no ref".to_string()),
        )];
        assert!(land(first, &mut unswapped, Some(&mut refused)).is_empty());
        assert!(refused.0.contains_key("npcdb"));

        let second = vec![
            (Table::Npc, stems(&["other"]), Ok(())),
            (Table::Item, stems(&["apple"]), Ok(())),
        ];
        let mut named = land(second, &mut unswapped, Some(&mut refused));
        named.sort();
        assert_eq!(named, ["apple", "minion", "other"]);
        assert!(unswapped.is_empty());
        assert!(refused.0.is_empty());
    }

    #[test]
    fn a_row_loads_from_the_docs_source() {
        let mut app = App::new();
        install(&mut app);
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            RowsPlugin,
        ));
        let row: Handle<RowText> = app
            .world()
            .resource::<AssetServer>()
            .load(format!("{SOURCE}://npcdb/agis.mdx"));
        for _ in 0..2_000 {
            app.update();
            if let Some(text) = app.world().resource::<Assets<RowText>>().get(&row) {
                assert!(text.0.starts_with("---"), "not a row: {:.40}", text.0);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!(
            "the row never loaded: {:?}",
            app.world().resource::<AssetServer>().load_state(&row)
        );
    }

    #[test]
    fn a_refused_row_keeps_the_last_table() {
        let docs = copied("refused");
        let before = NpcId::of("minion").art().cloned();
        assert!(before.is_some(), "the golem has art to keep");
        let golem = std::fs::read_to_string(docs.join("npcdb/minion.mdx")).unwrap();
        let broken = golem
            .lines()
            .filter(|line| !line.starts_with("ref:"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(docs.join("npcdb/minion.mdx"), broken).unwrap();

        let done = Table::Npc.swap(&docs);
        let _ = std::fs::remove_dir_all(docs.parent().unwrap());
        assert!(done.is_err(), "a row with no ref was read");
        assert_eq!(NpcId::of("minion").art().cloned(), before);
    }

    #[test]
    fn a_saved_row_is_read_again_and_swapped_in() {
        let stem = "rows-watch-dummy";
        let docs = copied("saved");
        let row = another_minion(&docs, stem);
        std::fs::write(docs.join(format!("npcdb/{stem}.mdx")), &row).unwrap();

        let mut app = App::new();
        install_at(&mut app, &docs);
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            RowsPlugin,
        ))
        .init_resource::<Refused>();
        let held = |app: &App| {
            let rows = app.world().resource::<Rows>();
            let texts = app.world().resource::<Assets<RowText>>();
            !rows.handles.is_empty() && rows.handles.iter().all(|row| texts.contains(row))
        };
        for _ in 0..5_000 {
            app.update();
            if held(&app) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(held(&app), "the rows never loaded");

        // Past the watcher's debounce, so the save is told apart from the load.
        std::thread::sleep(std::time::Duration::from_millis(300));
        std::fs::write(docs.join(format!("npcdb/{stem}.mdx")), format!("{row}\n")).unwrap();

        let mut named = Vec::new();
        for _ in 0..1_000 {
            app.update();
            named.extend(
                app.world()
                    .resource::<Messages<Swapped>>()
                    .iter_current_update_messages()
                    .flat_map(|Swapped(stems)| stems.clone()),
            );
            if !named.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(docs.parent().unwrap());
        assert_eq!(
            named,
            [stem],
            "refused: {:?}",
            app.world().resource::<Refused>().0
        );
        assert!(NpcId::of(stem).art().is_some());
        assert!(app.world().resource::<Refused>().0.is_empty());
    }
}
