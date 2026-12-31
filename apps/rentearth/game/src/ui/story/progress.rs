//! What the player's conversations leave behind, and which lines they have
//! read, kept between runs by name, so a scene edited since forgets only what
//! it no longer has.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use bevy::tasks::IoTaskPool;
use bevy_kbve_dialogue::{Book, DialogueProgress, Kept, Memory, NodeId};
use kbve_i18n::I18n;
use prost::Message as _;

use super::script::Script;
use super::{Playing, Remembered, Story};
use crate::actors::camera::Eye;
use crate::base::Screen;
use crate::base::kept::{self, Opened};
use crate::ui::language::keys::story as said;
use crate::ui::{self, SHADE, WARN};

/// Seconds the player is told their story is not kept, and pixels that is off
/// the foot of the screen, over the tips.
const TOLD: f32 = 12.0;
const OVER: f32 = 96.0;

/// Where it is kept: `RENTEARTH_STORY_KEPT`, or the player's own data; nowhere
/// while a scene is rehearsed or shot.
#[derive(Resource, Clone)]
pub(super) struct Progress(pub(super) Option<PathBuf>);

/// The files there that could be neither read nor copied, so what they hold is
/// kept nowhere this run; gone once the player is told.
#[derive(Resource, Debug, PartialEq)]
pub(super) struct Unkept(pub(super) Vec<PathBuf>);

/// Each line read to its end, by node; named `graph/node` only when kept.
/// What was kept naming no node there is now stays as it was.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Read {
    pub nodes: HashSet<NodeId>,
    gone: Vec<String>,
}

impl Read {
    pub(super) fn has(&self, playing: &Playing) -> bool {
        self.nodes.contains(&playing.at)
    }

    fn named(book: &Book, names: BTreeSet<String>) -> Self {
        let mut read = Self::default();
        for name in names {
            let found = name
                .split_once('/')
                .and_then(|(graph, node)| book.node_named(book.graph_id(graph)?, node));
            match found {
                Some(node) => {
                    read.nodes.insert(node);
                }
                None => read.gone.push(name),
            }
        }
        read
    }

    fn names(&self, book: &Book) -> BTreeSet<String> {
        let named = self.nodes.iter().filter_map(|&at| {
            let node = book.node(at)?;
            Some(format!("{}/{}", book.graph(node.graph)?.r#ref, node.id))
        });
        named.chain(self.gone.iter().cloned()).collect()
    }
}

#[derive(serde::Deserialize, Default, PartialEq, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Saved {
    memory: Kept,
    read: BTreeSet<String>,
}

/// The file `name` is kept in: the one `switch` names, or beside the save
/// `RENTEARTH_SAVE` names, or the player's own data; nowhere while a scene is rehearsed or shot.
pub(super) fn kept_in(switch: &str, name: &str) -> Option<PathBuf> {
    let named = crate::base::dev::get(switch).map(PathBuf::from);
    let rehearsed = ["RENTEARTH_STORY", "RENTEARTH_SHOT", "RENTEARTH_STORY_EVERY"]
        .iter()
        .any(|name| crate::base::dev::set(name));
    let folder = match crate::base::dev::set("RENTEARTH_SAVE") {
        true => crate::base::save::folder().map(Path::to_path_buf),
        false => dirs::data_dir().map(|dir| dir.join("rentearth")),
    };
    file(named, folder.filter(|_| !rehearsed), name)
}

fn file(named: Option<PathBuf>, folder: Option<PathBuf>, name: &str) -> Option<PathBuf> {
    named.or_else(|| Some(folder?.join(name)))
}

impl Progress {
    pub(super) fn found() -> Self {
        Self(kept_in("RENTEARTH_STORY_KEPT", "story.binpb"))
    }

    /// What was kept, and nothing written from here on where that could be
    /// neither read nor copied.
    pub(super) fn read(&mut self, script: &Script) -> (Memory, Read, Option<Unkept>) {
        let (saved, unkept) = match self.0.as_deref().map(read) {
            Some(Opened::Read(saved)) => (saved, None),
            Some(Opened::Stuck(file)) => {
                self.0 = None;
                (Saved::default(), Some(Unkept(vec![file])))
            }
            Some(Opened::Missing | Opened::Aside) | None => default(),
        };
        let memory = Memory::restored(&script.book, &saved.memory);
        (memory, Read::named(&script.book, saved.read), unkept)
    }
}

/// What `file` holds, itself in the older JSON when it was named so, or the
/// `.json` beside it while there is no `file`.
fn read(file: &Path) -> Opened<Saved> {
    match kept::open(file, decoded) {
        Opened::Missing => kept::open_json(&file.with_extension("json")),
        opened => opened,
    }
}

fn decoded(bytes: &[u8]) -> Result<Saved, String> {
    // `write` always names a memory, so an empty file was cut off.
    if bytes.is_empty() {
        return Err("it is empty".into());
    }
    // No `DialogueProgress` starts with a brace: it would be a group in field 15.
    if bytes.starts_with(b"{") {
        return serde_json::from_slice(bytes).map_err(|why| why.to_string());
    }
    let kept: DialogueProgress = kept::decode(bytes)?;
    Ok(Saved {
        memory: kept.memory.unwrap_or_default().into(),
        read: kept.read.into_iter().collect(),
    })
}

fn write(file: &Path, saved: Saved) -> std::io::Result<()> {
    let kept = DialogueProgress {
        memory: Some(saved.memory.into()),
        read: saved.read.into_iter().collect(),
    };
    kept::write_bytes(file, &kept.encode_to_vec())
}

/// A line is read once the scene has gone past it.
pub(super) fn mark(story: Res<Story>, mut read: ResMut<Read>, mut was: Local<Option<NodeId>>) {
    let now = story.0.as_ref().map(|playing| playing.at);
    if *was != now {
        if let Some(left) = was.take() {
            read.nodes.insert(left);
        }
        *was = now;
    }
}

/// Writes what was remembered and read, off the frame, whenever it is more
/// than it was.
pub(super) fn keep(
    progress: Res<Progress>,
    script: Res<Script>,
    (memory, read): (Res<Remembered>, Res<Read>),
    replay: Option<Res<crate::tools::views::Replay>>,
    mut was: Local<Option<Saved>>,
) {
    if progress.0.is_none() || replay.is_some() || !(memory.is_changed() || read.is_changed()) {
        return;
    }
    let saved = Saved {
        memory: memory.0.kept(&script.book),
        read: read.names(&script.book),
    };
    match was.replace(saved.clone()) {
        None => return,
        Some(was) if was == saved => return,
        Some(_) => {}
    }
    let Some(file) = progress.0.clone() else {
        return;
    };
    IoTaskPool::get()
        .spawn(async move {
            if let Err(why) = write(&file, saved) {
                warn!("story: {} not written: {why}", file.display());
            }
        })
        .detach();
}

/// On the line that says the story is not kept, and for how long yet.
#[derive(Component)]
pub(super) struct Telling(f32);

/// Tells the player once, in the world and out of a scene, that the story is not kept.
#[allow(clippy::too_many_arguments)]
pub(super) fn tell(
    mut commands: Commands,
    time: Res<Time<Real>>,
    unkept: Option<Res<Unkept>>,
    (screen, story, words): (Res<State<Screen>>, Res<Story>, Res<I18n>),
    eye: Query<Entity, With<Eye>>,
    mut up: Query<(Entity, &mut Telling)>,
) {
    for (line, mut telling) in &mut up {
        telling.0 -= time.delta_secs().min(0.1);
        if telling.0 <= 0.0 {
            commands.entity(line).despawn();
        }
    }
    let (Some(unkept), Ok(eye)) = (unkept, eye.single()) else {
        return;
    };
    if *screen.get() != Screen::Playing || story.0.is_some() {
        return;
    }
    let lines = unkept
        .0
        .iter()
        .map(|file| words.fmt(said::NOT_KEPT, &[("path", &file.display())]));
    let words = lines.collect::<Vec<_>>().join("\n");
    commands.spawn((
        Telling(TOLD),
        UiTargetCamera(eye),
        GlobalZIndex(40),
        Node {
            position_type: PositionType::Absolute,
            bottom: ui::px(OVER),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(ui::px(40.0), ui::px(6.0)),
            ..default()
        },
        ui::band(SHADE.with_alpha(0.6)),
        Pickable::IGNORE,
        children![(ui::text(&words, 15.0, WARN), Pickable::IGNORE)],
    ));
    commands.remove_resource::<Unkept>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_comes_back_next_run() {
        let script = Script::baked("en");
        let file =
            std::env::temp_dir().join(format!("rentearth-story-{}.binpb", std::process::id()));
        let mut memory = Memory::default();
        let graph = bevy_kbve_dialogue::GraphId(0);
        script.book.open(graph, &mut memory, &(), &mut |_| {});
        let saved = Saved {
            memory: memory.kept(&script.book),
            read: BTreeSet::from(["zero-hour/cold_open".to_string(), "gone/line".to_string()]),
        };
        write(&file, saved.clone()).unwrap();
        let (back, read, _) = Progress(Some(file.clone())).read(&script);
        assert_eq!(back, memory);
        assert_ne!(memory, Memory::default());
        assert_eq!(read.nodes.len(), 1, "a line there is now is held by node");
        assert_eq!(
            read.names(&script.book),
            saved.read,
            "and one gone is kept as it was"
        );
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_json_save_is_read_until_there_is_a_binpb() {
        let dir = std::env::temp_dir().join(format!("rentearth-story-old-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("story.binpb");
        let old = r#"{
            "memory": {
                "flags": ["met"],
                "seen": ["zero-hour/cold_open"],
                "taken": ["zero-hour/cold_open/go"],
                "counts": [["zero-hour", null, 2], ["zero-hour", "trust", -1]]
            },
            "read": ["zero-hour/cold_open"]
        }"#;
        std::fs::write(dir.join("story.json"), old).unwrap();
        let Opened::Read(saved) = read(&file) else {
            panic!("the json is not read");
        };
        assert_eq!(
            saved.memory,
            Kept {
                flags: vec!["met".into()],
                seen: vec!["zero-hour/cold_open".into()],
                taken: vec!["zero-hour/cold_open/go".into()],
                counts: vec![
                    ("zero-hour".into(), None, 2),
                    ("zero-hour".into(), Some("trust".into()), -1),
                ],
            }
        );
        assert_eq!(saved.read, BTreeSet::from(["zero-hour/cold_open".into()]));
        let named = dir.join("story.json");
        assert_eq!(
            read(&named),
            Opened::Read(saved.clone()),
            "a json file named itself"
        );
        write(&named, saved.clone()).unwrap();
        assert_eq!(
            read(&named),
            Opened::Read(saved.clone()),
            "and once written over"
        );

        write(&file, saved.clone()).unwrap();
        assert_eq!(read(&file), Opened::Read(saved));
        write(&file, Saved::default()).unwrap();
        assert_eq!(
            read(&file),
            Opened::Read(Saved::default()),
            "the json is done with"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn it_is_kept_in_the_saves_folder_unless_a_file_is_named() {
        let folder = || Some(PathBuf::from("save"));
        assert_eq!(
            file(None, folder(), "story.binpb"),
            Some("save/story.binpb".into())
        );
        assert_eq!(
            file(Some("mine".into()), folder(), "story.binpb"),
            Some("mine".into())
        );
        assert_eq!(file(None, None, "story.binpb"), None);
    }

    #[test]
    fn nothing_kept_is_a_fresh_start() {
        let script = Script::baked("en");
        let file = std::env::temp_dir().join("rentearth-story-none.binpb");
        assert_eq!(Progress(Some(file)).read(&script).0, Memory::default());
        assert_eq!(Progress(None).read(&script).1, Read::default());
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rentearth-story-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn some() -> Saved {
        Saved {
            memory: Kept {
                flags: vec!["met".into()],
                ..default()
            },
            read: BTreeSet::from(["zero-hour/cold_open".to_string()]),
        }
    }

    fn whole(dir: &Path) -> Vec<u8> {
        let file = dir.join("whole");
        write(&file, some()).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        std::fs::remove_file(file).unwrap();
        bytes
    }

    /// A run of the game from `file`: what it started from, a new line read,
    /// and whatever that writes waited for.
    fn run(file: &Path) -> (App, Read) {
        let script = Script::baked("en");
        let mut progress = Progress(Some(file.to_path_buf()));
        let (memory, read, unkept) = progress.read(&script);
        let keeps = progress.0.is_some();
        let begun = read.clone();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(progress)
            .insert_resource(script)
            .insert_resource(Remembered(memory))
            .insert_resource(read)
            .init_resource::<Story>()
            .insert_resource(State::new(Screen::Playing))
            .insert_resource(crate::ui::language::words("en"))
            .add_systems(Update, (keep, tell).chain());
        if let Some(unkept) = unkept {
            app.insert_resource(unkept);
        }
        app.world_mut().spawn(Eye);
        app.update();
        let was = std::fs::read(file).ok();
        app.world_mut()
            .resource_mut::<Read>()
            .gone
            .push("new/line".into());
        app.update();
        let tries = if keeps { 1_000 } else { 20 };
        for _ in 0..tries {
            if std::fs::read(file).ok() != was {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        (app, begun)
    }

    fn told(app: &mut App) -> Vec<String> {
        let mut lines = app.world_mut().query::<&Text>();
        lines.iter(app.world()).map(|text| text.0.clone()).collect()
    }

    fn kept_new(file: &Path) -> bool {
        matches!(read(file), Opened::Read(saved) if saved.read.contains("new/line"))
    }

    #[test]
    fn a_missing_file_starts_fresh_and_is_written() {
        let dir = folder("missing");
        let file = dir.join("story.binpb");
        let (mut app, begun) = run(&file);
        assert_eq!(begun, Read::default());
        assert!(kept_new(&file));
        assert_eq!(told(&mut app), Vec::<String>::new());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no copy");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_unread_is_set_aside_before_it_is_written_over() {
        let dir = folder("damaged");
        let whole = whole(&dir);
        let mut damaged = whole.clone();
        damaged[1] = 0xff;
        let cases: [(&str, &[u8]); 5] = [
            ("damaged", &damaged),
            ("cut-off", &whole[..whole.len() - 1]),
            ("empty", b""),
            ("broken-json", br#"{"memory": nonsense}"#),
            ("cut-off-json", br#"{"memory": {"flags": ["met"#),
        ];
        for (name, bytes) in cases {
            let file = dir.join(format!("{name}.binpb"));
            std::fs::write(&file, bytes).unwrap();
            let (_, begun) = run(&file);
            assert_eq!(begun, Read::default(), "{name}");
            assert!(kept_new(&file), "{name}");
            let copy = dir.join(format!("{name}.binpb.unread"));
            assert_eq!(std::fs::read(copy).unwrap(), bytes, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn entries(saved: &Saved) -> usize {
        let Kept {
            flags,
            seen,
            taken,
            counts,
        } = &saved.memory;
        saved.read.len() + flags.len() + seen.len() + taken.len() + counts.len()
    }

    #[test]
    fn a_changed_byte_seldom_drops_an_entry_unseen() {
        let bytes = OLDER;
        let whole = entries(&decoded(bytes).unwrap());
        let (mut loose, mut dropped) = (0, 0);
        for at in 0..bytes.len() {
            for to in 0..=u8::MAX {
                let mut bytes = bytes.to_vec();
                bytes[at] = to;
                let Ok(kept) = DialogueProgress::decode(bytes.as_slice()) else {
                    continue;
                };
                let held = Saved {
                    memory: kept.memory.unwrap_or_default().into(),
                    read: kept.read.into_iter().collect(),
                };
                loose += usize::from(entries(&held) < whole);
                dropped += decoded(&bytes).map_or(0, |it| usize::from(entries(&it) < whole));
            }
        }
        assert!(dropped * 10 < loose, "{dropped} of {loose}");
    }

    /// A save as the first game to write one in proto wrote it. Never write it anew.
    const OLDER: &[u8] = b"\x0a\x60\x0a\x03met\x12\x13zero-hour/cold_open\
        \x1a\x16zero-hour/cold_open/go\
        \x22\x0d\x0a\x09zero-hour\x18\x02\
        \x22\x1d\x0a\x09zero-hour\x12\x05trust\x18\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01\
        \x12\x13zero-hour/cold_open\x12\x09gone/line";

    #[test]
    fn the_save_of_an_older_game_is_read_whole() {
        let saved = decoded(OLDER).unwrap();
        let memory = Kept {
            flags: vec!["met".into()],
            seen: vec!["zero-hour/cold_open".into()],
            taken: vec!["zero-hour/cold_open/go".into()],
            counts: vec![
                ("zero-hour".into(), None, 2),
                ("zero-hour".into(), Some("trust".into()), -1),
            ],
        };
        assert_eq!(saved.memory, memory);
        let read = ["gone/line", "zero-hour/cold_open"].map(String::from);
        assert_eq!(saved.read, BTreeSet::from(read));
    }

    #[test]
    fn a_json_key_no_game_wrote_is_damage() {
        assert!(decoded(br#"{"reac": ["zero-hour/cold_open"]}"#).is_err());
        assert!(decoded(br#"{"read": ["zero-hour/cold_open"]}"#).is_ok());
    }

    #[test]
    fn a_broken_json_beside_is_set_aside_too() {
        let dir = folder("beside");
        let (file, old) = (dir.join("story.binpb"), dir.join("story.json"));
        std::fs::write(&old, "{").unwrap();
        let _ = run(&file);
        assert!(kept_new(&file));
        for kept in [old, dir.join("story.json.unread")] {
            assert_eq!(std::fs::read(kept).unwrap(), b"{");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_second_damaged_save_leaves_the_first_copy() {
        let dir = folder("second");
        let file = dir.join("story.binpb");
        for bytes in [b"\xff1", b"\xff2"] {
            std::fs::write(&file, bytes).unwrap();
            let _ = run(&file);
            assert!(kept_new(&file));
        }
        let copy = |name: &str| std::fs::read(dir.join(name)).unwrap();
        assert_eq!(copy("story.binpb.unread"), b"\xff1");
        assert_eq!(copy("story.binpb.unread.2"), b"\xff2");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// The name leaves room for the `.new` of a write and not for `.unread`,
    /// so only holding back keeps the file, whoever runs this.
    #[cfg(unix)]
    #[test]
    fn a_save_that_cannot_be_copied_is_never_written_and_the_player_is_told() {
        let dir = folder("uncopied");
        let file = dir.join("s".repeat(250));
        std::fs::write(&file, b"\xff").unwrap();
        kept::write_bytes(&file, b"\xff").expect("it could be written over");
        let (mut app, begun) = run(&file);
        assert_eq!(begun, Read::default());
        assert_eq!(std::fs::read(&file).unwrap(), b"\xff");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let lines = told(&mut app);
        assert_eq!(lines.len(), 1, "said once: {lines:?}");
        assert!(lines[0].contains(&file.display().to_string()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_or_a_file_shut_to_the_game_is_left_as_it_was() {
        use std::os::unix::fs::PermissionsExt as _;
        let shut = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let dir = folder("shut");
        let file = dir.join("story.binpb");
        std::fs::write(&file, b"\xff").unwrap();
        shut(&dir, 0o555);
        // Root is let in whatever the mode.
        if std::fs::write(dir.join("root"), "").is_ok() {
            shut(&dir, 0o755);
            std::fs::remove_dir_all(dir).unwrap();
            return;
        }
        let (mut app, _) = run(&file);
        assert_eq!(told(&mut app).len(), 1, "the folder");
        shut(&dir, 0o755);
        shut(&file, 0o000);
        let (mut app, _) = run(&file);
        assert_eq!(told(&mut app).len(), 1, "the file");
        shut(&file, 0o644);
        assert_eq!(std::fs::read(&file).unwrap(), b"\xff");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_player_is_told_in_the_world_and_not_for_ever() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Story>()
            .insert_resource(Unkept(vec!["story.binpb".into()]))
            .insert_resource(State::new(Screen::Title))
            .insert_resource(crate::ui::language::words("en"))
            .add_systems(Update, tell);
        app.world_mut().spawn(Eye);
        app.update();
        assert!(told(&mut app).is_empty(), "not over the title");
        app.insert_resource(State::new(Screen::Playing));
        app.world_mut().resource_mut::<Story>().0 = super::super::tests::a_scene();
        app.update();
        assert!(told(&mut app).is_empty(), "not over a scene");
        app.world_mut().resource_mut::<Story>().0 = None;
        app.update();
        assert_eq!(told(&mut app).len(), 1);
        let mut up = app.world_mut().query::<&mut Telling>();
        up.single_mut(app.world_mut()).unwrap().0 = 0.0;
        app.update();
        app.update();
        assert!(told(&mut app).is_empty());
    }
}
