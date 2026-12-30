//! # kbve-i18n
//!
//! The Rust reader for `schemas/i18n`. Catalogs are plain JSON there, nested
//! groups addressed by dotted key, with `{{name}}` slots, and TypeScript and
//! Godot read the same files. English is authoritative: any other locale may
//! be incomplete, and a key it lacks falls back to English.
//!
//! ```rust
//! use kbve_i18n::{Catalog, I18n};
//!
//! let en = Catalog::from_json(r#"{
//!     "help": {"run": "Run"},
//!     "craft": {"done": "{{what}} done."},
//!     "bag": {"matches_one": "One match", "matches_other": "{{count}} matches"}
//! }"#)?;
//! let mut i18n = I18n::new(en);
//! i18n.switch("es", Catalog::from_json(r#"{"help":{"run":"Correr"}}"#)?);
//! assert_eq!(i18n.get("help.run"), "Correr");
//! assert_eq!(i18n.fmt("craft.done", &[("what", &"Bread")]), "Bread done.");
//! assert_eq!(i18n.count("bag.matches", 3, &[]), "3 matches");
//! # Ok::<(), kbve_i18n::Fault>(())
//! ```
//!
//! With the `bevy` feature, [`I18n`] is a resource.
#![deny(missing_docs)]

mod catalog;
mod fill;
pub mod keys;
mod plural;

use std::fmt::Display;

pub use catalog::{Catalog, Fault};
pub use fill::fill;
pub use plural::Plural;

/// The strings a surface shows: the chosen locale over English.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "bevy", derive(bevy::prelude::Resource))]
pub struct I18n {
    locale: String,
    chosen: Option<Catalog>,
    english: Catalog,
}

impl I18n {
    /// English only.
    pub fn new(english: Catalog) -> Self {
        Self {
            locale: "en".into(),
            chosen: None,
            english,
        }
    }

    /// Shows `catalog` as `locale`, English beneath it.
    pub fn switch(&mut self, locale: impl Into<String>, catalog: Catalog) {
        self.locale = locale.into();
        self.chosen = Some(catalog);
    }

    /// Back to English alone.
    pub fn english_only(&mut self) {
        self.locale = "en".into();
        self.chosen = None;
    }

    /// The locale code shown, as `locales.json` names it.
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// The text under `key`. A plural family's own key reads as its `_other`
    /// form, unfilled. A key English lacks too shows itself: a generated
    /// constant cannot be one, so only a hand-typed key gets that far.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.find(key)
            .or_else(|| self.find(&format!("{key}{}", Plural::Other.suffix())))
            .unwrap_or(key)
    }

    /// The text under `key` with its slots filled.
    pub fn fmt(&self, key: &str, args: &[(&str, &dyn Display)]) -> String {
        fill(self.get(key), args)
    }

    /// The form of the plural family `key` that `n` takes in this locale,
    /// with `{{count}}` and `args` filled. A form the locale lacks falls back
    /// to the locale's own `_other`, then to the form English gives `n`. A
    /// key with no forms is read as it is.
    pub fn count(&self, key: &str, n: u64, args: &[(&str, &dyn Display)]) -> String {
        let form = |plural: Plural| format!("{key}{}", plural.suffix());
        // The locale's `_other` before English: a translator who wrote only
        // `_one` and `_other` should not see a round million turn English.
        let chosen = self.chosen.as_ref().and_then(|catalog| {
            catalog
                .get(&form(Plural::of(&self.locale, n)))
                .or_else(|| catalog.get(&form(Plural::Other)))
        });
        let text = chosen
            .or_else(|| self.english.get(&form(Plural::of("en", n))))
            .or_else(|| self.english.get(&form(Plural::Other)))
            .unwrap_or_else(|| self.get(key));
        let mut filled: Vec<(&str, &dyn Display)> = Vec::with_capacity(args.len() + 1);
        filled.push(("count", &n));
        filled.extend_from_slice(args);
        fill(text, &filled)
    }

    fn find(&self, key: &str) -> Option<&str> {
        self.chosen
            .as_ref()
            .and_then(|c| c.get(key))
            .or_else(|| self.english.get(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i18n() -> I18n {
        let en = Catalog::from_json(r#"{"hi": "Hello", "done": "{{what}} done."}"#).unwrap();
        let mut i18n = I18n::new(en);
        i18n.switch("es", Catalog::from_json(r#"{"hi": "Hola"}"#).unwrap());
        i18n
    }

    fn found() -> Catalog {
        Catalog::from_json(
            r#"{"found_one": "One match", "found_other": "{{count}} matches in {{bag}}"}"#,
        )
        .unwrap()
    }

    fn counted(locale: &str, translation: &str) -> I18n {
        let mut i18n = I18n::new(found());
        i18n.switch(locale, Catalog::from_json(translation).unwrap());
        i18n
    }

    #[test]
    fn a_missing_translation_falls_back_to_english() {
        let i18n = i18n();
        assert_eq!(i18n.locale(), "es");
        assert_eq!(i18n.get("hi"), "Hola");
        assert_eq!(i18n.fmt("done", &[("what", &"Pan")]), "Pan done.");
    }

    #[test]
    fn an_unknown_key_shows_itself_rather_than_nothing() {
        let mut i18n = i18n();
        assert_eq!(i18n.get("nope"), "nope");
        i18n.english_only();
        assert_eq!(i18n.get("hi"), "Hello");
    }

    #[test]
    fn a_count_picks_the_english_form() {
        let i18n = I18n::new(found());
        let bag: [(&str, &dyn Display); 1] = [("bag", &"the bag")];
        assert_eq!(i18n.count("found", 1, &bag), "One match");
        assert_eq!(i18n.count("found", 0, &bag), "0 matches in the bag");
        assert_eq!(i18n.count("found", 7, &bag), "7 matches in the bag");
    }

    #[test]
    fn a_count_picks_the_locale_s_own_form() {
        let pt = counted(
            "pt",
            r#"{"found_one": "{{count}} achado", "found_other": "{{count}} achados"}"#,
        );
        assert_eq!(pt.count("found", 0, &[]), "0 achado");
        assert_eq!(pt.count("found", 2, &[]), "2 achados");
        let es = counted(
            "es",
            r#"{"found_one": "{{count}} hallazgo", "found_many": "{{count}} de hallazgos", "found_other": "{{count}} hallazgos"}"#,
        );
        assert_eq!(es.count("found", 1_000_000, &[]), "1000000 de hallazgos");
        assert_eq!(es.count("found", 0, &[]), "0 hallazgos");
        let ja = counted("ja", r#"{"found_other": "{{count}} 件"}"#);
        assert_eq!(ja.count("found", 1, &[]), "1 件");
    }

    #[test]
    fn a_missing_form_falls_back_to_the_locale_s_other_then_english() {
        let es = counted("es", r#"{"found_other": "{{count}} hallazgos"}"#);
        assert_eq!(es.count("found", 1, &[]), "1 hallazgos");
        let hi = counted("hi", "{}");
        assert_eq!(hi.count("found", 0, &[("bag", &"x")]), "0 matches in x");
        assert_eq!(hi.count("found", 1, &[]), "One match");
        let unknown = counted("tlh", "{}");
        assert_eq!(unknown.count("found", 1, &[]), "One match");
    }

    #[test]
    fn a_family_read_whole_is_its_other_form_and_a_plain_key_can_be_counted() {
        assert_eq!(i18n().count("done", 3, &[("what", &"Pan")]), "Pan done.");
        let i18n = counted("es", "{}");
        assert_eq!(i18n.get("found"), "{{count}} matches in {{bag}}");
        assert_eq!(i18n.count("nope", 2, &[]), "nope");
    }
}
