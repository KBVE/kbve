//! A scene as it is drawn: the world dimmed behind, the actors, the balloons
//! and what can be said back, inside a comic panel's border.

use std::collections::{BTreeMap, HashMap};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::ecs::system::SystemParam;
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use kbve_proto::kbve::dialogue::v1::{DialogueBubble, DialogueLayout, StageShot};

use super::alive::{Lids, Mouth, TICK};
use super::script::{Script, Shown as ShownFace};
use super::stage::{Actor, Effect, Tint};
use super::{EFFECT, Playing, Story};
use crate::actors::camera::Eye;
use crate::actors::model::Cast;
use crate::actors::people::{Ally, Npc, Player};
use crate::items::gear::{Slot, Wears};

const SHADER: Handle<Shader> = uuid_handle!("6f0b5c1e-2d84-4a97-b3e6-91c7d05a48f2");
/// The faces a line is lettered in, the first that has a letter taking it:
/// `moon run rentearth:fonts` (kbve.story.fonts) makes the others.
const FONTS: [&str; 3] = [
    "fonts/ComicNeue-Bold.ttf",
    "fonts/NotoSansDevanagari-Bold.ttf",
    "fonts/NotoSansJP-Bold.ttf",
];
const INK: Color = Color::srgb(0.04, 0.04, 0.06);
const PAPER: Color = Color::srgb(1.0, 0.997, 0.97);
const TAG: Color = Color::srgb(1.0, 0.83, 0.26);
const CLOSED: Color = Color::srgb(0.55, 0.55, 0.55);

/// Shares of the screen's height: a bust, a whole figure, a letter, the
/// panel's white gutter and its line.
const BUST: f32 = 0.82;
const WHOLE: f32 = 0.96;
const LETTER: f32 = 0.041;
const GUTTER: f32 = 0.012;
const LINE: f32 = 0.005;
/// Of the art's own size that a balloon's corners are drawn, on a screen
/// 1080 high.
const CORNER: f32 = 0.6;
/// Of the art, how far in from its edge a balloon's line lies, and how long
/// a tail is for its width.
const RIM: f32 = 17.0;
/// Seconds a balloon takes to pop up.
const POP: f32 = 0.14;

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(UiMaterialPlugin::<Portrait>::default())
            .insert_resource(Sheets::read())
            .add_systems(Startup, (load, compile))
            .add_systems(Update, reletter.before(super::play))
            .add_systems(
                Update,
                (raise, people, words, place, choices, prompt, look_back)
                    .chain()
                    .after(super::play),
            );
    }
}

/// What says whether someone is beside the player to be talked to.
#[derive(SystemParam)]
#[allow(clippy::type_complexity)]
pub struct Beside<'w, 's> {
    pub(super) player: Query<'w, 's, &'static Transform, With<Player>>,
    pub(super) npcs: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Npc,
            Option<&'static Wears>,
        ),
        Without<crate::actors::people::mark::Felled>,
    >,
    pub(super) worn: Query<'w, 's, &'static Wears, With<Player>>,
    pub(super) allies_worn: Query<'w, 's, (&'static Cast, Option<&'static Wears>), With<Ally>>,
    pub(super) aboard: Query<'w, 's, (), With<crate::craft::ship::Aboard>>,
    pub(super) bag: Res<'w, crate::ui::inventory::Open>,
}

#[derive(serde::Deserialize)]
struct Sheet {
    size: [f32; 2],
    /// What is worn in it, of the slots it shows; the others of those are
    /// bare.
    wears: BTreeMap<String, String>,
    format: String,
    sprites: HashMap<String, HashMap<String, [f32; 2]>>,
    kept: HashMap<String, Kept>,
    /// What moves of each face, by what `alive` names it.
    #[serde(default)]
    moving: HashMap<String, HashMap<String, Moving>>,
    /// The pictures a face is sprung into by.
    #[serde(default)]
    acted: HashMap<String, Vec<Acted>>,
    /// Faces acted through to another, by the name they are cued by.
    #[serde(default)]
    clips: HashMap<String, Clip>,
}

/// A face acted through to another (`bake/clips`): its pictures, kept as the
/// face's are, and what it ends as.
#[derive(serde::Deserialize)]
struct Clip {
    then: String,
    /// Whether the line is said in it, the mouth and all.
    says: bool,
    pictures: HashMap<String, Kept>,
}

/// Where it lies, and the set it is kept with where that is another.
#[derive(serde::Deserialize)]
struct Moving {
    #[serde(rename = "box")]
    lies: [f32; 4],
    of: Option<String>,
}

/// One picture of a face sprung or acted into: where it lies, or which of the
/// clip's it is, and for how many pictures.
#[derive(serde::Deserialize)]
struct Acted {
    #[serde(rename = "box")]
    lies: Option<[f32; 4]>,
    picture: Option<String>,
    ticks: u32,
}

/// How a face is kept: a picture of where it lies in its whole sprite (left,
/// top, width, height), all of it or what it changes of another face; or as
/// another it is no different from.
#[derive(serde::Deserialize)]
struct Kept {
    #[serde(rename = "box")]
    lies: Option<[f32; 4]>,
    over: Option<String>,
    #[serde(rename = "as")]
    same: Option<String>,
}

/// A picture and where it lies in the whole sprite: left, top, right and
/// bottom, in shares of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Layer {
    pub path: String,
    pub lies: Vec4,
}

/// A face and what moves of it: a picture, another that stands in for part of
/// it, and those that do for part of that.
#[derive(Debug, Clone, PartialEq)]
pub struct Layers<T> {
    pub base: T,
    pub patch: Option<T>,
    lids: [Option<T>; 2],
    mouths: [Option<T>; 4],
    acted: Vec<Act<T>>,
    /// Whether what is acted says the line itself.
    pub says: bool,
}

/// A picture up while a face is acted into, and one that stands in for part
/// of it, for so many pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Act<T> {
    pub base: T,
    pub patch: Option<T>,
    ticks: u32,
}

/// A picture that is loaded once it is wanted, and let go of with this.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub path: std::sync::Arc<str>,
    lies: Vec4,
    loaded: Option<Handle<Image>>,
}

impl Picture {
    /// Asked for, if it has yet to be.
    fn ask(&mut self, assets: &AssetServer) -> bool {
        let asked = self.loaded.is_none();
        if asked {
            let load = assets
                .load_builder()
                .with_settings(|s: &mut ImageLoaderSettings| {
                    s.asset_usage = RenderAssetUsages::RENDER_WORLD;
                });
            self.loaded = Some(load.load(self.path.to_string()));
        }
        asked
    }

    fn ready(&self, assets: &AssetServer) -> Option<(Handle<Image>, Vec4)> {
        let picture = self.loaded.as_ref()?;
        assets
            .is_loaded(picture)
            .then(|| (picture.clone(), self.lies))
    }
}

pub type Face = Layers<Picture>;
/// What is loaded, or will be, of everyone who may be on stage soon.
pub type Faces = bevy::platform::collections::HashMap<ShownFace, Face>;

/// Someone's face looked up by name without owning the names: hashed as the
/// owned pair is.
#[derive(Hash)]
pub struct FaceOf<'a>(pub &'a str, pub &'a str);

impl bevy::platform::collections::Equivalent<ShownFace> for FaceOf<'_> {
    fn equivalent(&self, (who, face): &ShownFace) -> bool {
        self.0 == who && self.1 == face
    }
}

/// How many lines before it is shown a face is loaded.
pub const AHEAD: u32 = 2;
/// Pictures asked for a frame: the whole of a scene at once is a frame lost
/// to uploading it.
const ASKED: usize = 2;

/// Loads what is ahead a little a frame, the nearest first, and lets go of
/// what no longer is. What is up now is not waited for.
pub fn stream(
    faces: &mut Faces,
    ahead: &[(u32, ShownFace)],
    sheets: &Sheets,
    assets: &AssetServer,
) {
    faces.retain(|shown, _| ahead.iter().any(|(_, wanted)| wanted == shown));
    let mut left = ASKED;
    for off in 0..=AHEAD {
        for (_, shown) in ahead.iter().filter(|(at, _)| *at == off) {
            if !faces.contains_key(shown) {
                let Some(layers) = sheets.layers(&shown.0, &shown.1) else {
                    continue;
                };
                faces.insert(shown.clone(), layers.unloaded());
            }
            let Some(face) = faces.get_mut(shown) else {
                continue;
            };
            for (n, picture) in face.each().enumerate() {
                let now = off == 0 && n < 2;
                if (now || left > 0) && picture.ask(assets) && !now {
                    left -= 1;
                }
            }
        }
    }
}

impl Layers<Layer> {
    fn unloaded(self) -> Face {
        let one = |at: Layer| Picture {
            path: at.path.into(),
            lies: at.lies,
            loaded: None,
        };
        Layers {
            base: one(self.base),
            patch: self.patch.map(one),
            lids: self.lids.map(|at| at.map(one)),
            mouths: self.mouths.map(|at| at.map(one)),
            acted: (self.acted.into_iter())
                .map(|act| Act {
                    base: one(act.base),
                    patch: act.patch.map(one),
                    ticks: act.ticks,
                })
                .collect(),
            says: self.says,
        }
    }
}

impl<T> Layers<T> {
    /// What is up instead, this long after the face was changed to.
    pub fn act(&self, held: f32) -> Option<&Act<T>> {
        let mut left = held / TICK;
        self.acted.iter().find(|act| {
            left -= act.ticks as f32;
            left < 0.0
        })
    }
}

impl Face {
    /// The still first, and what moves of it in the order it is missed.
    fn each(&mut self) -> impl Iterator<Item = &mut Picture> {
        let acted = (self.acted.iter_mut())
            .flat_map(|act| std::iter::once(&mut act.base).chain(&mut act.patch));
        std::iter::once(&mut self.base)
            .chain(&mut self.patch)
            .chain(acted)
            .chain(self.mouths.iter_mut().flatten())
            .chain(self.lids.iter_mut().flatten())
    }

    fn is_loaded(&self, assets: &AssetServer) -> bool {
        let patch = self.patch.as_ref();
        self.base.ready(assets).is_some() && patch.is_none_or(|at| at.ready(assets).is_some())
    }
}

#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
struct Seen {
    base: Vec4,
    patch: Vec4,
    lids: Vec4,
    mouth: Vec4,
    light: Vec4,
    turned: Vec4,
}

/// An actor's face as it is drawn (`portrait.wesl`).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone, PartialEq)]
struct Portrait {
    #[uniform(0)]
    seen: Seen,
    #[texture(1)]
    #[sampler(2)]
    base: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    patch: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    lids: Handle<Image>,
    #[texture(7)]
    #[sampler(8)]
    mouth: Handle<Image>,
}

impl UiMaterial for Portrait {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

impl Portrait {
    fn of(face: &Face, actor: &Actor, mouth: Option<Mouth>, assets: &AssetServer) -> Self {
        let ready = |at: Option<&Picture>| at.and_then(|at| at.ready(assets));
        let act = face.act(actor.held()).filter(|act| {
            let patch = act.patch.as_ref();
            ready(Some(&act.base)).is_some() && patch.is_none_or(|at| ready(Some(at)).is_some())
        });
        let still = act.is_none();
        let nothing = || (Handle::default(), Vec4::ZERO);
        let (base, lies) =
            ready(Some(act.map_or(&face.base, |act| &act.base))).unwrap_or_else(nothing);
        let over = |at: Option<&Picture>| {
            let at = ready(at.filter(|_| still));
            at.unwrap_or((base.clone(), Vec4::ZERO))
        };
        let patch = match act {
            Some(act) => ready(act.patch.as_ref()),
            None => ready(face.patch.as_ref()),
        };
        let (patch, patch_lies) = patch.unwrap_or((base.clone(), Vec4::ZERO));
        let lids = actor.lids().and_then(|at| face.lids[at as usize].as_ref());
        let (lids, lids_lie) = over(lids);
        let mouth = mouth.and_then(|at| face.mouths[at as usize].as_ref());
        let (mouth, mouth_lies) = over(mouth);
        let pose = actor.pose();
        let light = Color::srgba(pose.light, pose.light, pose.light, pose.solid);
        Self {
            seen: Seen {
                base: lies,
                patch: patch_lies,
                lids: lids_lie,
                mouth: mouth_lies,
                light: light.to_linear().to_vec4(),
                turned: Vec4::splat(if pose.flip { 1.0 } else { 0.0 }),
            },
            base,
            patch,
            lids,
            mouth,
        }
    }
}

fn compile(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &SHADER,
        Shader::from_wesl(
            include_str!("portrait.wesl"),
            "rentearth/portrait.wesl".to_owned(),
        ),
    );
}

/// The slots a bust shows.
const SEEN: [Slot; 3] = [Slot::Head, Slot::Torso, Slot::Back];

impl Sheet {
    /// How near it is to what is worn: a slot the same, and failing that one
    /// left bare before one wearing something else.
    fn like(&self, worn: &Wears) -> usize {
        let near = |slot: &Slot| match (worn.0.get(slot), self.wears.get(slot.name())) {
            (worn, drawn) if worn == drawn => 2,
            (_, None) => 1,
            _ => 0,
        };
        SEEN.iter().map(near).sum()
    }
}

/// Each character's sprites and where their faces are, by shot and by what
/// they are drawn wearing.
#[derive(Resource, Default)]
pub struct Sheets {
    drawn: HashMap<(String, &'static str), BTreeMap<String, Sheet>>,
    /// What everyone on stage is wearing; one not here is as dressed as can be.
    wearing: HashMap<String, Wears>,
}

impl Sheets {
    pub fn read() -> Self {
        let mut drawn = HashMap::new();
        let dirs = |at: std::path::PathBuf| {
            let read = std::fs::read_dir(at).into_iter().flatten().flatten();
            read.map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    entry.path(),
                )
            })
        };
        for (who, home) in dirs(crate::assets_dir().join("story/cast")) {
            for shot in ["bust", "full"] {
                let mut ways = BTreeMap::new();
                for (key, way) in dirs(home.join(shot)) {
                    let Ok(text) = std::fs::read_to_string(way.join("cast.json")) else {
                        continue;
                    };
                    match serde_json::from_str(&text) {
                        Ok(sheet) => {
                            ways.insert(key, sheet);
                        }
                        Err(why) => warn!("story: {who}'s {shot} sheet {key}: {why}"),
                    }
                }
                if !ways.is_empty() {
                    drawn.insert((who.clone(), shot), ways);
                }
            }
        }
        Self {
            drawn,
            wearing: HashMap::new(),
        }
    }

    /// What everyone about to be on stage is wearing.
    /// Whether it is not what they were.
    pub fn dress(&mut self, wearing: HashMap<String, Wears>) -> bool {
        let changed = self.wearing != wearing;
        self.wearing = wearing;
        changed
    }

    /// The sheet for a shot, or the bust where there is none, drawn in what
    /// is worn or the nearest to it: its key, itself and the shot it is of.
    fn sheet(&self, who: &str, shot: &'static str) -> Option<(&str, &Sheet, &'static str)> {
        let cast = self.drawn_as(who)?;
        let (ways, shot) = [shot, "bust"]
            .into_iter()
            .find_map(|shot| Some((self.drawn.get(&(cast.to_string(), shot))?, shot)))?;
        let worn = self.wearing.get(who);
        let (key, sheet) = ways.iter().max_by_key(|(_, sheet)| match worn {
            Some(worn) => sheet.like(worn),
            None => sheet.wears.len() * 2,
        })?;
        Some((key, sheet, shot))
    }

    /// Whose pictures someone is drawn from: their own, or those of the
    /// character their npcdb row is modelled on. None for an id with neither.
    fn drawn_as<'a>(&self, who: &'a str) -> Option<&'a str> {
        if self.drawn.contains_key(&(who.to_string(), "bust")) {
            return Some(who);
        }
        let npc = crate::base::rows::npc(who)?;
        Some(crate::base::rows::said(npc, "rentearth.cast").unwrap_or(super::script::PLAYER))
    }

    /// Whether a face is drawn of someone, whatever they wear, rather than
    /// stood in for.
    pub fn drawn(&self, who: &str, face: &str) -> bool {
        self.drawn_as(who)
            .and_then(|cast| self.drawn.get(&(cast.to_string(), "bust")))
            .is_some_and(|ways| {
                let drawn =
                    |way: &Sheet| way.sprites.contains_key(face) || way.clips.contains_key(face);
                ways.values().all(drawn)
            })
    }

    /// The pictures that make up a face, each where it lies in the whole
    /// sprite. A still face, where that one is not drawn.
    pub fn layers(&self, who: &str, face: &str) -> Option<Layers<Layer>> {
        let (key, sheet, shot) = self.sheet(who, "bust")?;
        let who = self.drawn_as(who)?;
        let kept = |face: &str| sheet.kept.get(face);
        let clip = sheet.clips.get(face);
        let acting = face;
        let face = clip.map_or(face, |clip| clip.then.as_str());
        let shown = kept(face).map_or("neutral", |_| face);
        let layer = |of: &str, name: &str, [left, top, wide, tall]: [f32; 4]| {
            let [w, h] = sheet.size;
            Layer {
                path: format!("story/cast/{who}/{shot}/{of}/{name}.{}", sheet.format),
                lies: Vec4::new(left / w, top / h, (left + wide) / w, (top + tall) / h),
            }
        };
        let of_it = |face: &str| Some(layer(key, face, kept(face)?.lies?));
        let moving = sheet.moving.get(shown);
        let part = |name: &str| {
            let at = moving?.get(name)?;
            let of = at.of.as_deref().unwrap_or(key);
            Some(layer(of, &format!("{shown}-{name}"), at.lies))
        };
        let acts = sheet.acted.get(clip.map_or(shown, |_| acting));
        let acted = acts
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(n, act)| {
                let one = |name: &str, lies| layer(key, &format!("{acting}-{name}"), lies);
                let (base, patch) = match (&act.picture, clip) {
                    (Some(name), Some(clip)) => {
                        let how = clip.pictures.get(name)?;
                        match &how.over {
                            Some(under) => {
                                let under_lies = clip.pictures.get(under)?.lies?;
                                (one(under, under_lies), Some(one(name, how.lies?)))
                            }
                            None => (one(name, how.lies?), None),
                        }
                    }
                    _ => (layer(key, &format!("{shown}-act{n}"), act.lies?), None),
                };
                Some(Act {
                    base,
                    patch,
                    ticks: act.ticks,
                })
            });
        let same = kept(shown)?.same.as_deref().unwrap_or(shown);
        let (base, patch) = match &kept(same)?.over {
            Some(base) => (of_it(base)?, of_it(same)),
            None => (of_it(same)?, None),
        };
        Some(Layers {
            base,
            patch,
            lids: Lids::NAMES.map(part),
            mouths: Mouth::NAMES.map(part),
            acted: acted.collect(),
            says: clip.is_some_and(|clip| clip.says),
        })
    }

    /// Whether someone is drawn being sprung into a face, whatever they wear.
    #[cfg(test)]
    pub fn acted(&self, who: &str, face: &str) -> bool {
        self.drawn_as(who)
            .and_then(|cast| self.drawn.get(&(cast.to_string(), "bust")))
            .is_some_and(|ways| ways.values().all(|way| way.acted.contains_key(face)))
    }

    /// Where a face's feature is, in shares of its sprite.
    fn anchor(&self, actor: &Actor, what: &str) -> Vec2 {
        let found = self.sheet(&actor.who, "bust").and_then(|(_, sheet, _)| {
            let face = sheet.clips.get(&actor.expression).map(|clip| &clip.then);
            let sprite = sheet
                .sprites
                .get(face.unwrap_or(&actor.expression))
                .or_else(|| sheet.sprites.get("neutral"))?;
            Some(Vec2::from(*sprite.get(what)?) / Vec2::from(sheet.size))
        });
        found.unwrap_or(Vec2::new(0.5, 0.5))
    }

    fn aspect(&self, who: &str) -> f32 {
        self.sheet(who, "bust")
            .map_or(1.0, |(_, sheet, _)| sheet.size[0] / sheet.size[1])
    }
}

#[derive(Resource)]
struct Art {
    font: FontSource,
    faces: Vec<Handle<Font>>,
    frames: HashMap<&'static str, Handle<Image>>,
    tails: HashMap<&'static str, Handle<Image>>,
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    let art = |kind: &str, part: &str| assets.load(format!("ui/balloons/{kind}{part}.png"));
    let kinds = [
        "speech",
        "thought",
        "shout",
        "whisper",
        "narration",
        "system",
    ];
    let faces: Vec<Handle<Font>> = FONTS.iter().map(|path| assets.load(*path)).collect();
    commands.insert_resource(Art {
        font: lettered(&faces, "en"),
        faces,
        frames: kinds.iter().map(|k| (*k, art(k, ""))).collect(),
        tails: kinds[..4].iter().map(|k| (*k, art(k, "_tail"))).collect(),
    });
}

/// The faces in the order a language reaches for them: its own script's
/// first, so its punctuation is its own and not the Latin face's.
fn lettered(faces: &[Handle<Font>], language: &str) -> FontSource {
    let first = match language {
        "ja" => Some(2),
        "hi" => Some(1),
        _ => None,
    };
    let order = first
        .into_iter()
        .chain((0..faces.len()).filter(|at| Some(*at) != first));
    FontSource::List(
        order
            .map(|at| FontSource::Handle(faces[at].clone()))
            .collect(),
    )
}

/// The story lettered as the language spoken reaches for its faces.
fn reletter(spoken: Res<crate::ui::language::Language>, art: Option<ResMut<Art>>) {
    if let Some(mut art) = art.filter(|_| spoken.is_changed()) {
        art.font = lettered(&art.faces, &spoken.0);
    }
}

fn kind(bubble: DialogueBubble) -> &'static str {
    match bubble {
        DialogueBubble::Unspecified | DialogueBubble::Speech => "speech",
        DialogueBubble::Thought => "thought",
        DialogueBubble::Shout => "shout",
        DialogueBubble::Whisper => "whisper",
        DialogueBubble::Narration => "narration",
        DialogueBubble::System => "system",
    }
}

#[derive(Component)]
pub struct Root;
#[derive(Component)]
struct Shade;
#[derive(Component)]
struct Boards;
#[derive(Component)]
struct Flash;
#[derive(Component)]
struct Lettering;
/// Who is drawn, and the face that is up.
#[derive(Component)]
struct Drawn {
    who: String,
    face: Face,
}
#[derive(Component)]
struct Balloon(f32);
#[derive(Component)]
struct Tail;
#[derive(Component)]
struct Shown;
#[derive(Component)]
struct Unshown;
#[derive(Component)]
struct More;
#[derive(Component)]
struct Offers;
#[derive(Component)]
pub struct Choice(pub usize);
#[derive(Component)]
pub struct Prompt;

fn whole() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    }
}

fn screen(eye: &Query<&Camera, With<Eye>>) -> Option<Vec2> {
    eye.single().ok()?.logical_viewport_size()
}

fn letters(art: &Art, size: f32) -> TextFont {
    TextFont {
        font: art.font.clone(),
        font_size: FontSize::Px(size),
        ..default()
    }
}

/// The panel put up when a scene opens and taken down when it ends.
#[allow(clippy::too_many_arguments)]
fn raise(
    mut commands: Commands,
    story: Res<Story>,
    eye: Query<Entity, With<Eye>>,
    camera: Query<&Camera, With<Eye>>,
    root: Query<Entity, With<Root>>,
    mut shade: Query<&mut BackgroundColor, (With<Shade>, Without<Flash>)>,
    mut flash: Query<&mut BackgroundColor, (With<Flash>, Without<Shade>)>,
    mut shaken: Query<&mut UiTransform, With<Boards>>,
    mut hud: Query<&mut Visibility, (With<crate::ui::hud::Hud>, Without<crate::ui::menu::Stowed>)>,
    time: Res<Time<Real>>,
) {
    let hidden = match story.0 {
        Some(_) => Visibility::Hidden,
        None => Visibility::Inherited,
    };
    for mut hud in &mut hud {
        if *hud != hidden {
            *hud = hidden;
        }
    }
    let Some(playing) = &story.0 else {
        for root in &root {
            commands.entity(root).despawn();
        }
        return;
    };
    let (Ok(eye), Some(size)) = (eye.single(), screen(&camera)) else {
        return;
    };
    if root.is_empty() {
        let gutter = Val::Px(GUTTER * size.y);
        commands
            .spawn((Root, UiTargetCamera(eye), GlobalZIndex(50), whole()))
            .with_children(|root| {
                root.spawn((Shade, whole(), BackgroundColor(Color::NONE)));
                root.spawn((Boards, whole(), UiTransform::default()));
                // The white gutter and the line inside it, over the actors
                // and under the words.
                root.spawn((
                    Node {
                        border: UiRect::all(gutter),
                        ..whole()
                    },
                    BorderColor::all(PAPER),
                ));
                root.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: gutter,
                        right: gutter,
                        top: gutter,
                        bottom: gutter,
                        border: UiRect::all(Val::Px(LINE * size.y)),
                        ..default()
                    },
                    BorderColor::all(INK),
                ));
                root.spawn((Lettering, whole()));
                root.spawn((Flash, whole(), BackgroundColor(Color::NONE)));
            });
        return;
    }
    let want = match playing.tint {
        Tint::Clear => Color::srgba(0.02, 0.02, 0.03, 0.35),
        Tint::Dusk => Color::srgba(0.28, 0.12, 0.05, 0.5),
        Tint::Night => Color::srgba(0.02, 0.04, 0.12, 0.66),
        Tint::Alarm => Color::srgba(0.42, 0.02, 0.03, 0.55),
    };
    for mut shade in &mut shade {
        let near = 1.0 - (-5.0 * time.delta_secs()).exp();
        let next = shade.0.mix(&want, near);
        if next != shade.0 {
            shade.0 = next;
        }
    }
    let (mut light, mut off) = (0.0_f32, Vec2::ZERO);
    for (effect, at) in &playing.effects {
        let left = 1.0 - at / EFFECT;
        match effect {
            Effect::Flash => light = light.max(left * left),
            Effect::Shake => {
                off += Vec2::new((at * 71.0).sin(), (at * 53.0).cos()) * left * 0.012 * size.y;
            }
        }
    }
    for mut flash in &mut flash {
        let next = Color::srgba(1.0, 1.0, 1.0, light * 0.9);
        if flash.0 != next {
            flash.0 = next;
        }
    }
    for mut at in &mut shaken {
        let next = Val2::px(off.x, off.y);
        if at.translation != next {
            at.translation = next;
        }
    }
}

/// Where an actor's sprite lies on a screen: its top left corner and size.
fn board(actor: &Actor, sheets: &Sheets, size: Vec2) -> Rect {
    let pose = actor.pose();
    let share = match actor.shot {
        StageShot::Full => WHOLE,
        _ => BUST,
    };
    let tall = share * size.y * pose.scale;
    let wide = tall * sheets.aspect(&actor.who);
    let mut left = pose.x * size.x - wide / 2.0;
    // A bust is cut off where its picture ends: set far enough to its side
    // that the cut is off the screen.
    if actor.shot != StageShot::Full {
        if pose.x < 0.4 {
            left = left.min(0.0);
        } else if pose.x > 0.6 {
            left = left.max(size.x - wide);
        }
    }
    let at = Vec2::new(left + pose.off.x * tall, size.y - tall - pose.off.y * tall);
    Rect::from_corners(at, at + Vec2::new(wide, tall))
}

/// A feature of an actor's face, on the screen.
fn feature(actor: &Actor, sheets: &Sheets, size: Vec2, what: &str) -> Vec2 {
    let mut at = sheets.anchor(actor, what);
    if actor.pose().flip {
        at.x = 1.0 - at.x;
    }
    let board = board(actor, sheets, size);
    board.min + at * board.size()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn people(
    mut commands: Commands,
    story: Res<Story>,
    sheets: Res<Sheets>,
    assets: Res<AssetServer>,
    camera: Query<&Camera, With<Eye>>,
    boards: Query<Entity, With<Boards>>,
    mut portraits: ResMut<Assets<Portrait>>,
    mut drawn: Query<(
        Entity,
        &mut Drawn,
        &mut Node,
        &MaterialNode<Portrait>,
        &mut ZIndex,
    )>,
) {
    let (Some(playing), Some(size), Ok(boards)) = (&story.0, screen(&camera), boards.single())
    else {
        return;
    };
    for (entity, up, ..) in &drawn {
        if playing.stage.actor(&up.who).is_none() {
            commands.entity(entity).despawn();
        }
    }
    for actor in &playing.stage.actors {
        let Some(face) = playing.faces.get(&FaceOf(&actor.who, &actor.expression)) else {
            continue;
        };
        let mouth = playing.mouth(&actor.who);
        let Some((_, mut up, mut node, portrait, mut layer)) =
            drawn.iter_mut().find(|(_, up, ..)| up.who == actor.who)
        else {
            if face.is_loaded(&assets) {
                commands.entity(boards).with_child((
                    Drawn {
                        who: actor.who.clone(),
                        face: face.clone(),
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    MaterialNode(portraits.add(Portrait::of(face, actor, mouth, &assets))),
                    ZIndex(0),
                ));
            }
            continue;
        };
        // The last face is kept up until the next has loaded.
        if up.face != *face && face.is_loaded(&assets) {
            up.face = face.clone();
        }
        let at = board(actor, &sheets, size);
        let next = Node {
            position_type: PositionType::Absolute,
            left: Val::Px(at.min.x),
            top: Val::Px(at.min.y),
            width: Val::Px(at.width()),
            height: Val::Px(at.height()),
            ..default()
        };
        if *node != next {
            *node = next;
        }
        let next = Portrait::of(&up.face, actor, mouth, &assets);
        if portraits.get(&portrait.0) != Some(&next) {
            let _ = portraits.insert(&portrait.0, next);
        }
        if layer.0 != actor.layer {
            layer.0 = actor.layer;
        }
    }
}

fn frame(art: &Art, bubble: DialogueBubble, corner: f32) -> ImageNode {
    let kind = kind(bubble);
    let tiled = SliceScaleMode::Tile {
        stretch_value: corner,
    };
    ImageNode {
        image: art.frames[kind].clone(),
        image_mode: NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(96.0),
            center_scale_mode: SliceScaleMode::Stretch,
            sides_scale_mode: match kind {
                "speech" | "narration" | "system" => SliceScaleMode::Stretch,
                _ => tiled,
            },
            max_corner_scale: corner,
        }),
        visual_box: VisualBox::BorderBox,
        ..default()
    }
}

/// The line laid out anew when a new one is said, and its letters shown as
/// they are typed. The letters yet to come are laid out with it, clear, so
/// words do not move as they are typed.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn words(
    mut commands: Commands,
    story: Res<Story>,
    art: Res<Art>,
    camera: Query<&Camera, With<Eye>>,
    lettering: Query<Entity, With<Lettering>>,
    mut shown: Query<&mut Text, With<Shown>>,
    mut unshown: Query<&mut TextSpan, With<Unshown>>,
    mut more: Query<&mut Visibility, With<More>>,
    mut laid: Local<Option<(u32, Vec2)>>,
) {
    let (Some(playing), Some(size), Ok(lettering)) =
        (&story.0, screen(&camera), lettering.single())
    else {
        *laid = None;
        return;
    };
    if *laid != Some((playing.said, size)) {
        *laid = Some((playing.said, size));
        commands.entity(lettering).despawn_related::<Children>();
        if playing.layout != DialogueLayout::None && !playing.line.is_empty() {
            let scale = camera
                .single()
                .ok()
                .and_then(|c| c.target_scaling_factor())
                .unwrap_or(1.0);
            let corner = CORNER * size.y * scale / 1080.0;
            commands.entity(lettering).with_children(|layer| {
                lay(layer, playing, &art, size, corner);
            });
        }
        return;
    }
    let cut = playing
        .line
        .char_indices()
        .nth(playing.letters())
        .map_or(playing.line.len(), |(at, _)| {
            crate::ui::language::whole(&playing.line, at)
        });
    let (said, yet) = playing.line.split_at(cut);
    for mut text in &mut shown {
        if text.0 != said {
            text.0 = said.into();
        }
    }
    for mut text in &mut unshown {
        if text.0 != yet {
            text.0 = yet.into();
        }
    }
    for mut seen in &mut more {
        let next = match playing.typed() && playing.offers.is_empty() {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        };
        if *seen != next {
            *seen = next;
        }
    }
}

/// Lines a look back shows at once.
const BACK: usize = 9;

/// The lines said so far, up over the scene while the player looks back.
#[derive(Component, PartialEq)]
struct LookBack(usize, usize);

fn look_back(
    mut commands: Commands,
    story: Res<Story>,
    art: Res<Art>,
    camera: Query<&Camera, With<Eye>>,
    root: Query<Entity, With<Root>>,
    up: Query<(Entity, &LookBack)>,
) {
    let playing = story.0.as_ref();
    let want = playing.and_then(|p| Some(LookBack(p.heard.len(), p.looking_back?)));
    let now = up.single().ok();
    if now.map(|(_, at)| at) == want.as_ref() {
        return;
    }
    if let Some((was, _)) = now {
        commands.entity(was).despawn();
    }
    let (Some(playing), Some(want), Ok(root), Some(size)) =
        (playing, want, root.single(), screen(&camera))
    else {
        return;
    };
    let end = want.0 - want.1.min(want.0);
    let lines = &playing.heard[end.saturating_sub(BACK)..end];
    let edge = Val::Px(4.0 * GUTTER * size.y);
    commands.entity(root).with_children(|root| {
        root.spawn((
            want,
            Node {
                position_type: PositionType::Absolute,
                left: edge,
                right: edge,
                top: edge,
                bottom: edge,
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                row_gap: Val::Px(0.6 * LETTER * size.y),
                padding: UiRect::all(edge),
                border: UiRect::all(Val::Px(LINE * size.y)),
                ..default()
            },
            BorderColor::all(PAPER),
            BackgroundColor(INK.with_alpha(0.9)),
        ))
        .with_children(|log| {
            for heard in lines {
                let (said, colour) = match (&heard.name, heard.yours) {
                    (_, true) => (format!("> {}", heard.line), TAG),
                    (Some(name), _) => (format!("{name}: {}", heard.line), PAPER),
                    (None, _) => (heard.line.clone(), CLOSED),
                };
                log.spawn((
                    Text::new(said),
                    letters(&art, 0.7 * LETTER * size.y),
                    TextColor(colour),
                ));
            }
        });
    });
}

fn lay(layer: &mut ChildSpawnerCommands, playing: &Playing, art: &Art, size: Vec2, corner: f32) {
    let h = size.y;
    let bubble = playing.bubble;
    let shouted = bubble == DialogueBubble::Shout;
    let boxed = playing.layout == DialogueLayout::Box;
    let letter = LETTER * h * if shouted { 1.25 } else { 1.0 };
    let pad = UiRect::axes(
        Val::Px(h * if shouted { 0.062 } else { 0.046 }),
        Val::Px(h * if shouted { 0.056 } else { 0.04 }),
    );
    let node = match (boxed, bubble) {
        // A caption, at the top of the panel as in a comic.
        (true, DialogueBubble::Narration) => Node {
            left: Val::Px(0.05 * size.x),
            top: Val::Px(0.07 * h),
            max_width: Val::Px(0.5 * size.x),
            ..default()
        },
        (true, DialogueBubble::System) => Node {
            top: Val::Px(0.08 * h),
            left: Val::Px(0.25 * size.x),
            right: Val::Px(0.25 * size.x),
            justify_content: JustifyContent::Center,
            ..default()
        },
        (true, _) => Node {
            left: Val::Px(0.1 * size.x),
            right: Val::Px(0.1 * size.x),
            bottom: Val::Px(0.07 * h),
            min_height: Val::Px(0.2 * h),
            ..default()
        },
        (false, _) => Node {
            max_width: Val::Px(0.36 * size.x),
            ..default()
        },
    };
    let mut balloon = layer.spawn((
        Balloon(0.0),
        Node {
            position_type: PositionType::Absolute,
            padding: pad,
            min_width: Val::Px(0.16 * h),
            ..node
        },
        frame(art, bubble, corner),
        UiTransform::default(),
        Visibility::Hidden,
    ));
    let ink = match bubble {
        DialogueBubble::Whisper => Color::srgb(0.3, 0.3, 0.34),
        _ => INK,
    };
    balloon.with_children(|balloon| {
        balloon
            .spawn((
                Shown,
                Text::new(""),
                letters(art, letter),
                TextColor(ink),
                TextLayout::new(
                    match boxed {
                        true => Justify::Left,
                        false => Justify::Center,
                    },
                    LineBreak::WordBoundary,
                ),
            ))
            .with_child((
                Unshown,
                TextSpan::new(playing.line.clone()),
                letters(art, letter),
                TextColor(Color::NONE),
            ));
        if let Some(name) = &playing.name {
            balloon
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.035 * h),
                        top: Val::Px(-0.006 * h),
                        padding: UiRect::axes(Val::Px(0.012 * h), Val::Px(0.001 * h)),
                        border: UiRect::all(Val::Px(0.0032 * h)),
                        border_radius: BorderRadius::all(Val::Px(0.006 * h)),
                        ..default()
                    },
                    BackgroundColor(TAG),
                    BorderColor::all(INK),
                ))
                .with_child((
                    Text::new(name.clone()),
                    letters(art, 0.022 * h),
                    TextColor(INK),
                ));
        }
        balloon.spawn((
            More,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(0.034 * h),
                bottom: Val::Px(0.024 * h),
                width: Val::Px(0.011 * h),
                height: Val::Px(0.011 * h),
                ..default()
            },
            BackgroundColor(INK),
            UiTransform::from_rotation(Rot2::degrees(45.0)),
            Visibility::Hidden,
        ));
    });
    if !boxed && let Some(tail) = art.tails.get(kind(bubble)) {
        layer.spawn((
            Tail,
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ImageNode {
                image: tail.clone(),
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            UiTransform::default(),
            Visibility::Hidden,
        ));
    }
}

/// A tail, from a balloon to a mouth: its middle, its length, and the turn
/// from pointing straight down.
fn tail(balloon: Rect, mouth: Vec2, rim: f32, round: f32) -> (Vec2, f32, Rot2) {
    let way = mouth - balloon.center();
    let half = balloon.half_size() - Vec2::splat(rim);
    let reach = (half / way.abs().max(Vec2::splat(1e-3))).min_element();
    let mut from = balloon.center() + way * reach;
    // Off the round of the corners, where its root would stand clear.
    let flat = (half - Vec2::splat(round)).max(Vec2::ZERO);
    let off = from - balloon.center();
    if off.y.abs() >= half.y - 0.5 {
        from.x = balloon.center().x + off.x.clamp(-flat.x, flat.x);
    } else {
        from.y = balloon.center().y + off.y.clamp(-flat.y, flat.y);
    }
    let (along, far) = (mouth - from).normalize_and_length();
    // Its root covers the balloon's line, and it stops short of the lips.
    let start = from - along * rim * 0.35;
    let length = (far * 0.62).max(rim);
    (
        start + along * length / 2.0,
        length,
        Rot2::radians(along.to_angle() - std::f32::consts::FRAC_PI_2),
    )
}

/// Where a balloon of `size` goes for a speaker whose mouth and eyes are
/// there: beside the face, on the side the stage is, over the mouth.
fn beside(mouth: Vec2, eyes: Vec2, size: Vec2, screen: Vec2) -> Rect {
    let face = (mouth.y - eyes.y).abs().max(0.05 * screen.y) * 1.25;
    let margin = 0.04 * screen.y;
    let left = match mouth.x <= screen.x / 2.0 {
        true => mouth.x + face,
        false => mouth.x - face - size.x,
    };
    let at = Vec2::new(left, eyes.y - size.y * 0.85)
        .min(screen - size - margin)
        .max(Vec2::splat(margin));
    Rect::from_corners(at, at + size)
}

#[allow(clippy::type_complexity)]
fn place(
    time: Res<Time<Real>>,
    story: Res<Story>,
    sheets: Res<Sheets>,
    camera: Query<&Camera, With<Eye>>,
    mut balloons: Query<
        (
            &mut Balloon,
            &ComputedNode,
            &mut Node,
            &mut UiTransform,
            &mut Visibility,
        ),
        Without<Tail>,
    >,
    mut tails: Query<(&mut Node, &mut UiTransform, &mut Visibility), With<Tail>>,
) {
    let (Some(playing), Some(size)) = (&story.0, screen(&camera)) else {
        return;
    };
    let Ok((mut balloon, laid, mut node, mut grown, mut seen)) = balloons.single_mut() else {
        return;
    };
    let is = laid.size() * laid.inverse_scale_factor();
    // Not laid out yet, or yet to speak.
    if is.min_element() <= 0.0 || !playing.speaking() {
        return;
    }
    balloon.0 += time.delta_secs();
    let t = (balloon.0 / POP).clamp(0.0, 1.0);
    let scale = Vec2::splat(0.8 + 0.2 * (1.0 - (1.0 - t).powi(3)));
    if grown.scale != scale {
        grown.scale = scale;
    }
    if *seen != Visibility::Inherited {
        *seen = Visibility::Inherited;
    }
    let speaker = playing
        .speaker
        .as_deref()
        .and_then(|who| playing.stage.actor(who));
    let (DialogueLayout::Bubble, Some(actor)) = (playing.layout, speaker) else {
        return;
    };
    let mouth = feature(actor, &sheets, size, "mouth");
    let eyes = feature(actor, &sheets, size, "eyes");
    let at = beside(mouth, eyes, is, size);
    let (left, top) = (Val::Px(at.min.x), Val::Px(at.min.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
    let corner = CORNER * size.y / 1080.0;
    for (mut node, mut turned, mut seen) in &mut tails {
        let (middle, length, turn) = tail(at, mouth, RIM * corner * 1.6, 60.0 * corner);
        let wide = 0.042 * size.y;
        let next = Node {
            position_type: PositionType::Absolute,
            left: Val::Px(middle.x - wide / 2.0),
            top: Val::Px(middle.y - length / 2.0),
            width: Val::Px(wide),
            height: Val::Px(length),
            ..default()
        };
        if *node != next {
            *node = next;
        }
        if turned.rotation != turn {
            turned.rotation = turn;
        }
        let next = match t >= 1.0 {
            true => Visibility::Inherited,
            false => Visibility::Hidden,
        };
        if *seen != next {
            *seen = next;
        }
    }
}

/// What can be said back, put up once the line has been said.
#[allow(clippy::type_complexity)]
fn choices(
    mut commands: Commands,
    story: Res<Story>,
    art: Res<Art>,
    camera: Query<&Camera, With<Eye>>,
    root: Query<Entity, With<Root>>,
    offers: Query<Entity, With<Offers>>,
    mut rows: Query<(&Choice, &mut BackgroundColor)>,
) {
    let choosing = story.0.as_ref().filter(|playing| playing.choosing());
    let (Some(playing), Some(size), Ok(root)) = (choosing, screen(&camera), root.single()) else {
        for offers in &offers {
            commands.entity(offers).despawn();
        }
        return;
    };
    for (choice, mut paper) in &mut rows {
        let next = match choice.0 == playing.picked && playing.offers[choice.0].open {
            true => TAG,
            false => PAPER,
        };
        if paper.0 != next {
            paper.0 = next;
        }
    }
    if !offers.is_empty() {
        return;
    }
    let h = size.y;
    commands.entity(root).with_children(|root| {
        root.spawn((
            Offers,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(0.06 * h),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(0.014 * h),
                ..default()
            },
        ))
        .with_children(|list| {
            for (n, offer) in playing.offers.iter().enumerate() {
                list.spawn((
                    Choice(n),
                    Node {
                        min_width: Val::Px(0.34 * size.x),
                        justify_content: JustifyContent::Center,
                        padding: UiRect::axes(Val::Px(0.03 * h), Val::Px(0.012 * h)),
                        border: UiRect::all(Val::Px(0.0045 * h)),
                        border_radius: BorderRadius::all(Val::Px(0.012 * h)),
                        ..default()
                    },
                    BackgroundColor(PAPER),
                    BorderColor::all(INK),
                ))
                .with_child((
                    Text::new(format!("{}   {}", n + 1, offer.label)),
                    letters(&art, LETTER * h * 0.92),
                    TextColor(if offer.open { INK } else { CLOSED }),
                ));
            }
        });
    });
}

/// The key to press, beside someone with something to say.
#[allow(clippy::too_many_arguments)]
fn prompt(
    mut commands: Commands,
    story: Res<Story>,
    art: Res<Art>,
    script: Res<Script>,
    journal: Res<bevy_quests::Journal>,
    standing: Res<super::shadowcraft::Standing>,
    near: Beside,
    eye: Query<Entity, With<Eye>>,
    up: Query<Entity, With<Prompt>>,
) {
    let name = match story.0 {
        Some(_) => None,
        None => super::beckons(&near, &script, &journal, *standing),
    };
    match (name, up.iter().next()) {
        (Some(name), None) => {
            let Ok(eye) = eye.single() else {
                return;
            };
            commands
                .spawn((
                    Prompt,
                    UiTargetCamera(eye),
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Percent(100.0),
                        bottom: Val::Percent(8.0),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                ))
                .with_children(|row| {
                    row.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(14.0), Val::Px(5.0)),
                            border: UiRect::all(Val::Px(3.0)),
                            border_radius: BorderRadius::all(Val::Px(8.0)),
                            ..default()
                        },
                        BackgroundColor(TAG),
                        BorderColor::all(INK),
                    ))
                    .with_child((
                        Text::new(format!("H   {name}")),
                        letters(&art, 20.0),
                        TextColor(INK),
                    ));
                });
        }
        (None, Some(up)) => commands.entity(up).despawn(),
        _ => {}
    }
}

/// Every letter of `line` that none of `faces` has. A space and a line's end
/// are laid out rather than drawn; any other space is a letter.
#[cfg(test)]
pub fn unlettered(faces: &[ttf_parser::Face], line: &str) -> Vec<char> {
    let drawn = |letter: &char| faces.iter().any(|f| f.glyph_index(*letter).is_some());
    line.chars()
        .filter(|c| !matches!(c, ' ' | '\n') && !drawn(c))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Vec2 = Vec2::new(1920.0, 1080.0);

    #[test]
    fn a_balloon_stands_on_the_stage_s_side_of_the_face_and_on_the_screen() {
        let size = Vec2::new(600.0, 180.0);
        for x in [300.0, 1600.0] {
            let mouth = Vec2::new(x, 820.0);
            let at = beside(mouth, mouth - Vec2::Y * 150.0, size, SCREEN);
            assert!(at.min.min_element() >= 0.0 && at.max.x <= SCREEN.x && at.max.y <= SCREEN.y);
            assert!(!at.contains(mouth));
            assert_eq!(at.center().x > mouth.x, x < SCREEN.x / 2.0);
        }
    }

    fn wearing(way: &str) -> Sheets {
        let mut sheets = Sheets::read();
        sheets.dress([("rentearth-lucky".to_string(), Wears::parse(way))].into());
        sheets
    }

    fn worn_path(sheets: &Sheets) -> String {
        let layers = sheets.layers("rentearth-lucky", "grin").unwrap();
        layers.base.path
    }

    #[test]
    fn a_broker_is_drawn_as_whom_they_are_modelled_on_in_what_they_wear() {
        let mut sheets = Sheets::read();
        assert!(sheets.drawn("rentearth-broker", "neutral"));
        let gloved = "torso=soldier_v1,legs=soldier_v1,feet=soldier_v1,hands=soldier_v1";
        sheets.dress([("rentearth-broker".to_string(), Wears::parse(gloved))].into());
        let path = sheets
            .layers("rentearth-broker", "neutral")
            .unwrap()
            .base
            .path;
        assert!(
            path.starts_with("story/cast/rentearth-technician/bust/bare+soldier_v1+bare/"),
            "{path}"
        );
        let path = sheets
            .layers("rentearth-quist", "neutral")
            .unwrap()
            .base
            .path;
        assert!(path.starts_with("story/cast/rentearth-lucky/"), "{path}");
        assert!(!sheets.drawn("rentearth-nobody", "neutral"));
        assert!(sheets.layers("rentearth-nobody", "neutral").is_none());
    }

    #[test]
    fn every_face_is_made_of_pictures_there_are() {
        let sheets = Sheets::read();
        let mut patches = 0;
        for ((who, shot), ways) in &sheets.drawn {
            for (key, way) in ways {
                for face in way.sprites.keys() {
                    let how = &way.kept[face];
                    let face = how.same.as_ref().unwrap_or(face);
                    let how = &way.kept[face];
                    let base = how.over.as_ref().unwrap_or(face);
                    patches += usize::from(how.over.is_some());
                    assert!(way.kept[base].over.is_none() && way.kept[base].same.is_none());
                    for picture in [base, face] {
                        let path =
                            format!("story/cast/{who}/{shot}/{key}/{picture}.{}", way.format);
                        assert!(crate::assets_dir().join(&path).is_file(), "no {path}");
                    }
                }
                let moving = way.moving.iter().flat_map(|(face, parts)| {
                    parts.iter().map(move |(part, at)| {
                        let name = part.as_str();
                        assert!(Lids::NAMES.contains(&name) || Mouth::NAMES.contains(&name));
                        (at.of.as_ref().unwrap_or(key), format!("{face}-{part}"))
                    })
                });
                let acted = way
                    .acted
                    .iter()
                    .filter(|(face, _)| !way.clips.contains_key(*face));
                let acted = acted.flat_map(|(face, acts)| {
                    (0..acts.len()).map(move |n| (key, format!("{face}-act{n}")))
                });
                let clipped = way.clips.iter().flat_map(|(clip, made)| {
                    let kept = made.pictures.iter().filter(|(_, how)| how.lies.is_some());
                    kept.map(move |(name, _)| (key, format!("{clip}-{name}")))
                });
                for (of, picture) in moving.chain(acted).chain(clipped) {
                    let path = format!("story/cast/{who}/{shot}/{of}/{picture}.{}", way.format);
                    assert!(crate::assets_dir().join(&path).is_file(), "no {path}");
                }
            }
        }
        assert!(patches > 0);
    }

    #[test]
    fn a_face_is_sprung_into_and_then_held() {
        let layers = Layers {
            base: "still",
            patch: None,
            lids: [None; 2],
            mouths: [None; 4],
            acted: vec![
                Act {
                    base: "first",
                    patch: None,
                    ticks: 1,
                },
                Act {
                    base: "second",
                    patch: Some("over it"),
                    ticks: 2,
                },
            ],
            says: false,
        };
        assert_eq!(layers.act(TICK * 0.5).map(|act| act.base), Some("first"));
        assert_eq!(
            layers.act(TICK * 2.5).and_then(|act| act.patch),
            Some("over it")
        );
        assert_eq!(layers.act(TICK * 3.5), None);
        assert_eq!(layers.act(f32::INFINITY), None);
    }

    /// A letter no face has is drawn as an empty box, and nothing would say so.
    #[test]
    fn every_letter_a_line_says_in_any_language_is_one_a_face_can_letter() {
        let faces: Vec<Vec<u8>> = FONTS
            .iter()
            .map(|path| std::fs::read(crate::assets_dir().join(path)).unwrap())
            .collect();
        let faces: Vec<_> = faces
            .iter()
            .map(|bytes| ttf_parser::Face::parse(bytes, 0).unwrap())
            .collect();
        let mut lines: Vec<(&str, String)> = Vec::new();
        for (code, json) in kbve_registry::translations::BAKED {
            let words: serde_json::Value = serde_json::from_str(json).unwrap();
            let mut said = vec![words];
            while let Some(at) = said.pop() {
                match at {
                    serde_json::Value::Object(all) => said.extend(all.into_values()),
                    serde_json::Value::String(line) => lines.push((code, line)),
                    _ => {}
                }
            }
        }
        let english = Script::baked("en");
        for at in (0..).map(bevy_kbve_dialogue::NodeId) {
            let Some(node) = english.book.node(at) else {
                break;
            };
            lines.extend(node.texts.iter().map(|line| ("en", line.to_string())));
        }
        for (code, line) in lines {
            let missing = unlettered(&faces, &line);
            assert!(
                missing.is_empty(),
                "{code}: no face has {missing:?} of {line:?}: run `moon run rentearth:fonts`"
            );
        }
    }

    /// A face shipped without its licence beside it is one we may not ship.
    #[test]
    fn every_face_is_shipped_with_its_licence() {
        let fonts = crate::assets_dir().join("fonts");
        for entry in std::fs::read_dir(&fonts).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "ttf") {
                let stem = path.file_stem().unwrap().to_string_lossy();
                let family = stem.split('-').next().unwrap();
                let licence = fonts.join(format!("{family}-OFL.txt"));
                assert!(
                    licence.is_file(),
                    "{} has no {}",
                    path.display(),
                    licence.display()
                );
            }
        }
    }

    #[test]
    fn a_portrait_wears_what_is_worn() {
        for (way, key) in [
            ("soldier_v1", "soldier_v1+soldier_v1+soldier_v1"),
            ("soldier_v1,head=0", "bare+soldier_v1+soldier_v1"),
            ("soldier_v1,back=0", "soldier_v1+soldier_v1+bare"),
            ("head=soldier_v1", "soldier_v1+bare+bare"),
            ("0", "bare+bare+bare"),
            // Nothing drawn of it: bare, before something it is not.
            ("soldier_v1,head=crest", "bare+soldier_v1+soldier_v1"),
        ] {
            let path = worn_path(&wearing(way));
            assert!(
                path.contains(&format!("/{key}/")),
                "{way} is drawn by {path}"
            );
        }
        // One not in the world is as dressed as can be.
        let path = worn_path(&Sheets::read());
        assert!(
            path.contains("/soldier_v1+soldier_v1+soldier_v1/"),
            "{path}"
        );
    }

    /// An outfit baked since the portraits were is worn with none of its own.
    #[test]
    fn everything_that_can_be_worn_is_drawn_worn() {
        let sheets = Sheets::read();
        assert!(!sheets.drawn.is_empty());
        for ((who, shot), ways) in &sheets.drawn {
            if *shot != "bust" {
                continue;
            }
            let gear = crate::assets_dir().join(format!("models/{who}/gear"));
            let mut fits = [vec![None], vec![None], vec![None]];
            for entry in std::fs::read_dir(gear).unwrap().flatten() {
                let Ok(text) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                let outfit: serde_json::Value = serde_json::from_str(&text).unwrap();
                for (slot, fits) in SEEN.iter().zip(&mut fits) {
                    if !outfit["pieces"][slot.name()].is_null() {
                        let name = entry
                            .path()
                            .file_stem()
                            .unwrap()
                            .to_string_lossy()
                            .into_owned();
                        fits.push(Some(name));
                    }
                }
            }
            for head in &fits[0] {
                for torso in &fits[1] {
                    for back in &fits[2] {
                        let drawn = ways.values().any(|way| {
                            way.wears.get("head") == head.as_ref()
                                && way.wears.get("torso") == torso.as_ref()
                                && way.wears.get("back") == back.as_ref()
                        });
                        assert!(
                            drawn,
                            "{who} is not drawn in {head:?}, {torso:?} and {back:?}: run cast"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_tail_leaves_its_balloon_and_stops_short_of_the_mouth() {
        let balloon = Rect::new(500.0, 300.0, 1100.0, 480.0);
        let mouth = Vec2::new(400.0, 820.0);
        let (middle, length, turn) = tail(balloon, mouth, 14.0, 30.0);
        let down = turn * Vec2::Y;
        let (root, tip) = (middle - down * length / 2.0, middle + down * length / 2.0);
        assert!(balloon.contains(root), "{root} is in the balloon");
        assert!(!balloon.contains(tip), "{tip} is out of it");
        assert!(tip.distance(mouth) < root.distance(mouth));
        assert!(tip.distance(mouth) > 20.0);
    }
}
