//! The language the game speaks: one setting every reader follows, switched
//! while it runs. `RENTEARTH_LOCALE=<code>` asks for one; otherwise it is the
//! one last picked (`settings.json` beside the windows' places), the
//! machine's own where the game has it, and English.

use bevy::prelude::*;
use bevy::ui::UiSystems;
use kbve_i18n::Catalog;
use kbve_registry::translations;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::items::kinds::ItemDefs;
use crate::ui::settings::{Kept, Settings};

include!(concat!(env!("OUT_DIR"), "/i18n_keys.rs"));
include!(concat!(env!("OUT_DIR"), "/i18n_locales.rs"));

/// The menus' words in `code`, English beneath.
pub fn words(code: &str) -> kbve_i18n::I18n {
    let catalog = |code: &str| {
        let (_, json) = LOCALES.iter().find(|(at, _)| *at == code)?;
        Some(Catalog::from_json(json).expect("build.rs embedded a catalog"))
    };
    let mut words = kbve_i18n::I18n::new(catalog("en").expect("en has game.rentearth.json"));
    if let Some(chosen) = catalog(code).filter(|_| code != "en") {
        words.switch(code, chosen);
    }
    words
}

/// Every language offered, by its code and its own name for itself: a picker
/// is read by someone who cannot yet read the rest of it.
pub fn offered() -> &'static [(String, String)] {
    #[derive(serde::Deserialize)]
    struct Named {
        code: String,
        name: String,
    }
    static OFFERED: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    OFFERED.get_or_init(|| {
        let all: Vec<Named> = serde_json::from_str(include_str!(
            "../../../../../schemas/i18n/locales/locales.json"
        ))
        .expect("locales.json reads");
        all.into_iter()
            .filter(|at| at.code == "en" || translations::LOCALES.contains(&at.code.as_str()))
            .map(|at| (at.code, at.name))
            .collect()
    })
}

#[derive(Resource, Clone, Debug, PartialEq, Eq)]
pub struct Language(pub String);

impl Language {
    /// The one asked for, of those offered.
    pub fn of(asked: &str) -> Option<Self> {
        let code = asked.split(['-', '_', '.']).next()?.to_ascii_lowercase();
        let offered = offered().iter().any(|(at, _)| *at == code);
        offered.then_some(Self(code))
    }

    fn chosen(settings: &Settings) -> Self {
        let asked = crate::base::dev::get("RENTEARTH_LOCALE").map(String::from);
        let picked = settings.language.clone();
        let machine = sys_locale::get_locales();
        asked
            .into_iter()
            .chain(picked)
            .chain(machine)
            .find_map(|code| Self::of(&code))
            .unwrap_or_else(|| Self("en".into()))
    }

    /// How fast it reads, against English: a letter of some scripts carries
    /// a word's worth.
    pub fn pace(&self) -> f32 {
        match self.0.as_str() {
            "ja" | "zh" | "ko" => 0.45,
            _ => 1.0,
        }
    }
}

/// Bevy's own face, Fira Mono, whole: what Bevy carries of it is ASCII alone,
/// and every menu is lettered in it. `moon run rentearth:fonts` (kbve.story.fonts) puts it there.
const FACE: &[u8] = include_bytes!("../../assets/fonts/FiraMono-Medium.ttf");

/// The registry's rows in the language spoken, where they have it.
#[derive(Resource, Default)]
pub struct Translated(Option<Catalog>);

impl Translated {
    /// `field` of the `table` row `of`, or English where there is none.
    pub fn row<'a>(&'a self, table: &str, of: &str, field: &str, english: &'a str) -> &'a str {
        let key = translations::key(table, of, field);
        let said = self.0.as_ref().and_then(|words| words.get(&key));
        said.unwrap_or(english)
    }
}

fn catalog(code: &str) -> Option<Catalog> {
    let (_, json) = translations::BAKED.iter().find(|(at, _)| *at == code)?;
    Some(Catalog::from_json(json).expect("a baked catalog reads"))
}

/// Each item as English has it, to go back to.
#[derive(Resource, Default)]
struct English(std::collections::HashMap<String, (String, String)>);

/// The rows and the items said again in a language changed to.
fn speak(
    spoken: Res<Language>,
    mut translated: ResMut<Translated>,
    mut english: ResMut<English>,
    mut menu: ResMut<kbve_i18n::I18n>,
    defs: Option<ResMut<ItemDefs>>,
) {
    if spoken.is_changed() && menu.locale() != spoken.0 {
        *menu = words(&spoken.0);
    }
    let Some(mut defs) = defs else {
        return;
    };
    if !spoken.is_changed() && !defs.is_added() {
        return;
    }
    translated.0 = catalog(&spoken.0);
    for (key, def) in defs.0.iter_mut() {
        let (name, description) = english
            .0
            .entry(key.clone())
            .or_insert_with(|| (def.name.clone(), def.description.clone()));
        def.name = translated.row("itemdb", key, "name", name).to_string();
        def.description = translated
            .row("itemdb", key, "description", description)
            .to_string();
    }
}

/// Text in the default face falls through to the faces of other scripts.
fn lettered(mut texts: Query<&mut TextFont, Added<TextFont>>) {
    for mut text in &mut texts {
        if text.font == FontSource::default() {
            text.font = crate::ui::faces();
        }
    }
}

/// The end of the letter a byte of `text` is in: a Devanagari one, or a
/// letter and its marks, is several chars, and one cut short draws loose.
pub fn whole(text: &str, at: usize) -> usize {
    let at = at.min(text.len());
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    match cursor.is_boundary(text, 0) {
        Ok(true) => at,
        _ => cursor
            .next_boundary(text, 0)
            .ok()
            .flatten()
            .unwrap_or(text.len()),
    }
}

/// The first `letters` letters of `text`, and whether that is all of it.
pub fn first(text: &str, letters: usize) -> (&str, bool) {
    match text.grapheme_indices(true).nth(letters) {
        Some((at, _)) => (&text[..at], false),
        None => (text, true),
    }
}

pub struct LanguagePlugin;

impl Plugin for LanguagePlugin {
    fn build(&self, app: &mut App) {
        if let Some(mut fonts) = app.world_mut().get_resource_mut::<Assets<Font>>() {
            let face = Font::from_bytes(FACE.to_vec());
            if let Err(why) = fonts.insert(AssetId::default(), face) {
                warn!("language: the menus' face is not taken: {why}");
            }
        }
        let kept = Kept::found();
        let settings = kept.read();
        let spoken = Language::chosen(&settings);
        app.insert_resource(words(&spoken.0))
            .insert_resource(spoken)
            .insert_resource(settings)
            .insert_resource(kept)
            .init_resource::<Translated>()
            .init_resource::<English>()
            .add_systems(Update, speak)
            .add_systems(PostUpdate, lettered.before(UiSystems::Prepare));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_asked_for_as_a_machine_names_it() {
        assert_eq!(Language::of("es-MX"), Some(Language("es".into())));
        assert_eq!(Language::of("pt_BR.UTF-8"), Some(Language("pt".into())));
        assert_eq!(Language::of("JA"), Some(Language("ja".into())));
        assert_eq!(Language::of("xx"), None);
    }

    #[test]
    fn a_language_picked_is_the_one_spoken_next_time() {
        let file =
            std::env::temp_dir().join(format!("rentearth-settings-{}.json", std::process::id()));
        let kept = Kept(Some(file.clone()));
        kept.keep(&Settings {
            language: Some("ja".into()),
            ..default()
        });
        if !crate::base::dev::set("RENTEARTH_LOCALE") {
            assert_eq!(Language::chosen(&kept.read()), Language("ja".into()));
        }
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn every_menu_catalog_has_english_s_words_and_slots() {
        let english =
            Catalog::from_json(LOCALES.iter().find(|(c, _)| *c == "en").unwrap().1).unwrap();
        for (code, json) in LOCALES {
            let faults = Catalog::from_json(json).unwrap().check_against(&english);
            assert!(faults.is_empty(), "{code}: {faults:?}");
        }
        assert_eq!(words("ja").get(keys::menu::tabs::SETTINGS), "設定");
        assert_eq!(words("xx").get(keys::menu::tabs::SETTINGS), "Settings");
    }

    /// A name or a menu's word no face has a letter of is a row of empty boxes.
    #[test]
    fn every_language_s_own_name_is_one_the_menus_can_letter() {
        let read = |path: &str| std::fs::read(crate::assets_dir().join(path)).unwrap();
        let bytes = [
            FACE.to_vec(),
            read("fonts/NotoSansDevanagari-Bold.ttf"),
            read("fonts/NotoSansJP-Bold.ttf"),
        ];
        let faces: Vec<_> = bytes
            .iter()
            .map(|b| ttf_parser::Face::parse(b, 0).unwrap())
            .collect();
        let menus = LOCALES.iter().flat_map(|(code, json)| {
            let words = Catalog::from_json(json).unwrap();
            let lines: Vec<_> = words
                .keys()
                .map(|key| words.get(key).unwrap().to_string())
                .collect();
            lines.into_iter().map(move |line| (code.to_string(), line))
        });
        for (code, name) in offered().iter().cloned().chain(menus) {
            for letter in name.chars() {
                let drawn = faces.iter().any(|face| face.glyph_index(letter).is_some());
                assert!(
                    drawn,
                    "{code}: no face has {letter:?} of {name:?}: run `moon run rentearth:fonts`"
                );
            }
        }
    }

    #[test]
    fn text_in_the_default_face_falls_through_to_the_others_and_a_chosen_face_does_not() {
        let mut app = App::new();
        app.add_systems(Update, lettered);
        let plain = app.world_mut().spawn(TextFont::default()).id();
        let chosen = FontSource::Family("Comic Neue".into());
        let kept = app
            .world_mut()
            .spawn(TextFont {
                font: chosen.clone(),
                ..default()
            })
            .id();
        app.update();
        assert_eq!(
            app.world().get::<TextFont>(plain).unwrap().font,
            crate::ui::faces()
        );
        assert_eq!(app.world().get::<TextFont>(kept).unwrap().font, chosen);
    }

    #[test]
    fn a_letter_is_never_cut_in_two() {
        let hindi = "क्षत्रिय";
        let (cut, all) = first(hindi, 1);
        assert_eq!(cut, "क्ष");
        assert!(!all);
        assert_eq!(first("abc", 5), ("abc", true));
        // After क, before its virama: a char's end, inside the letter.
        assert_eq!(whole(hindi, "क".len()), "क्ष".len());
        assert_eq!(whole("abc", 1), 1);
    }

    #[test]
    fn an_item_is_named_in_the_language_spoken_and_in_english_where_it_has_none() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Language("es".into()))
            .insert_resource(words("en"))
            .init_resource::<Translated>()
            .init_resource::<English>()
            .insert_resource(ItemDefs::read())
            .add_systems(Update, speak);
        app.update();
        let defs = app.world().resource::<ItemDefs>();
        assert_eq!(app.world().resource::<kbve_i18n::I18n>().locale(), "es");
        let translated = catalog("es").unwrap();
        let named = translated.get("itemdb.iron-skin-potion.name");
        if let (Some(def), Some(named)) = (defs.get("iron-skin-potion"), named) {
            assert_eq!(def.name, named);
        }
        let boots = defs.get("soldier-boots").unwrap().name.clone();
        app.insert_resource(Language("en".into()));
        app.update();
        assert_eq!(
            app.world()
                .resource::<ItemDefs>()
                .get("soldier-boots")
                .unwrap()
                .name,
            boots
        );
    }

    #[test]
    fn english_is_offered_first_and_every_language_by_its_own_name() {
        let offered = offered();
        assert_eq!(offered[0].0, "en");
        assert!(offered.contains(&("ja".into(), "日本語".into())));
        assert_eq!(offered.len(), translations::LOCALES.len() + 1);
    }
}
