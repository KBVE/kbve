use std::collections::HashMap;

use serde_json::Value;

use crate::Plural;
use crate::fill::slots;

/// Why a catalog was refused, or why a translation disagrees with English.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Fault {
    /// The file is not JSON, or its root is not an object.
    #[error("not a catalog: {0}")]
    Json(String),
    /// A key holds a number, a list or null rather than text or a group.
    #[error("{0} is neither text nor a group of keys")]
    NotText(String),
    /// A key holds an empty string, which would render blank.
    #[error("{0} is blank")]
    Blank(String),
    /// Two namespaces merged into one catalog both define a key.
    #[error("{0} is defined twice")]
    Twice(String),
    /// A segment a key constant cannot be named after.
    #[error("{0} is not a key name: use a-z, 0-9 and _, not starting with a digit")]
    Name(String),
    /// A translation for a key English does not have.
    #[error("{0} is not in English")]
    Stale(String),
    /// A translation fills a slot its English text does not offer.
    #[error("{key} asks for {{{{{slot}}}}}, which English does not give it")]
    Slot {
        /// The key whose translation is wrong.
        key: String,
        /// The slot English has no value for.
        slot: String,
    },
    /// A translation leaves out a slot its English text fills, so what the
    /// slot says is lost in that language.
    #[error("{key} leaves out {{{{{slot}}}}}, which English says")]
    Dropped {
        /// The key whose translation is wrong.
        key: String,
        /// The slot the translation does not use.
        slot: String,
    },
    /// An English plural family with no `_other` form, which every locale's
    /// counts fall back to.
    #[error("{0} has plural forms but no {0}_other")]
    NoOther(String),
    /// A key that is both a sentence and a plural family's name.
    #[error("{0} is both a key and a plural family")]
    Both(String),
    /// A catalog file could not be read or a generated file written.
    #[error("{0}")]
    Io(String),
}

/// One locale's strings, addressed by dotted key (`help.panel.bag`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    strings: HashMap<String, String>,
}

impl Catalog {
    /// Reads one namespace file, as `schemas/i18n/locales/<lang>/*.json` holds.
    pub fn from_json(source: &str) -> Result<Self, Fault> {
        let root: Value = serde_json::from_str(source).map_err(|e| Fault::Json(e.to_string()))?;
        let Value::Object(top) = root else {
            return Err(Fault::Json("the root is not an object".into()));
        };
        let mut catalog = Self::default();
        for (name, value) in top {
            catalog.walk(name, value)?;
        }
        Ok(catalog)
    }

    fn walk(&mut self, key: String, value: Value) -> Result<(), Fault> {
        match value {
            Value::String(text) => self.insert(key, text),
            Value::Object(group) => {
                for (name, value) in group {
                    self.walk(format!("{key}.{name}"), value)?;
                }
                Ok(())
            }
            _ => Err(Fault::NotText(key)),
        }
    }

    /// Folds another namespace in. Namespaces share one key space, so a key
    /// both define is refused rather than one silently winning.
    pub fn merge(&mut self, other: Catalog) -> Result<(), Fault> {
        if let Some(key) = other.strings.keys().find(|k| self.strings.contains_key(*k)) {
            return Err(Fault::Twice(key.clone()));
        }
        self.strings.extend(other.strings);
        Ok(())
    }

    /// Adds one key, refused as [`Catalog::from_json`] refuses it: blank, or
    /// already there.
    pub fn insert(&mut self, key: impl Into<String>, text: impl Into<String>) -> Result<(), Fault> {
        let (key, text) = (key.into(), text.into());
        if text.is_empty() {
            return Err(Fault::Blank(key));
        }
        if self.strings.contains_key(&key) {
            return Err(Fault::Twice(key));
        }
        self.strings.insert(key, text);
        Ok(())
    }

    /// The text under `key`, if this locale has it.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.strings.get(key).map(String::as_str)
    }

    /// Every key, in no order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.strings.keys().map(String::as_str)
    }

    /// How many keys there are.
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// What is wrong with this catalog as a translation of `english`. Missing
    /// keys are not faults: they fall back.
    /// A plural form is held to its English family rather than to one English
    /// form, since a locale may need a form English has none of, and every
    /// form is given `{{count}}`.
    pub fn check_against(&self, english: &Catalog) -> Vec<Fault> {
        let mut faults = Vec::new();
        let mut keys: Vec<_> = self.strings.keys().collect();
        keys.sort();
        for key in keys {
            let plural = Plural::split(key).is_some_and(|(family, _)| english.has_family(family));
            let offered: Vec<&str> = match Plural::split(key) {
                Some((family, _)) if plural => Plural::ALL
                    .iter()
                    .filter_map(|form| english.get(&format!("{family}{}", form.suffix())))
                    .flat_map(slots)
                    .chain(["count"])
                    .collect(),
                _ => match english.get(key) {
                    Some(original) => slots(original).collect(),
                    None => {
                        faults.push(Fault::Stale(key.clone()));
                        continue;
                    }
                },
            };
            let asked: Vec<_> = slots(&self.strings[key]).collect();
            for slot in &asked {
                if !offered.contains(slot) {
                    faults.push(Fault::Slot {
                        key: key.clone(),
                        slot: slot.to_string(),
                    });
                }
            }
            // A form may rightly say less than its family: "one match" needs no count.
            for slot in offered.iter().filter(|_| !plural) {
                if !asked.contains(slot) {
                    faults.push(Fault::Dropped {
                        key: key.clone(),
                        slot: slot.to_string(),
                    });
                }
            }
        }
        faults
    }

    /// What is wrong with this catalog's plural families, read as English:
    /// each needs an `_other`, and none may share its name with a key.
    pub fn check_plurals(&self) -> Vec<Fault> {
        let mut families: Vec<&str> = self
            .keys()
            .filter_map(Plural::split)
            .map(|(family, _)| family)
            .collect();
        families.sort_unstable();
        families.dedup();
        let mut faults = Vec::new();
        for family in families {
            if self.strings.contains_key(family) {
                faults.push(Fault::Both(family.to_string()));
            }
            if !self.has_family(family) {
                faults.push(Fault::NoOther(family.to_string()));
            }
        }
        faults
    }

    fn has_family(&self, family: &str) -> bool {
        self.strings
            .contains_key(&format!("{family}{}", Plural::Other.suffix()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_groups_read_as_dotted_keys() {
        let catalog = Catalog::from_json(r#"{"help": {"panel": {"bag": "the bag"}}}"#).unwrap();
        assert_eq!(catalog.get("help.panel.bag"), Some("the bag"));
        assert_eq!(catalog.len(), 1);
    }

    #[test]
    fn a_blank_or_a_number_is_refused() {
        assert_eq!(
            Catalog::from_json(r#"{"a": {"b": ""}}"#),
            Err(Fault::Blank("a.b".into()))
        );
        assert_eq!(
            Catalog::from_json(r#"{"a": 3}"#),
            Err(Fault::NotText("a".into()))
        );
        assert!(matches!(Catalog::from_json("[]"), Err(Fault::Json(_))));
    }

    #[test]
    fn an_inserted_key_is_held_to_what_a_file_is() {
        let mut catalog = Catalog::default();
        catalog.insert("a.b", "text").unwrap();
        assert_eq!(catalog.get("a.b"), Some("text"));
        assert_eq!(
            catalog.insert("a.b", "again"),
            Err(Fault::Twice("a.b".into()))
        );
        assert_eq!(catalog.insert("a.c", ""), Err(Fault::Blank("a.c".into())));
    }

    #[test]
    fn namespaces_may_not_share_a_key() {
        let mut common = Catalog::from_json(r#"{"action": {"back": "Back"}}"#).unwrap();
        let game = Catalog::from_json(r#"{"action": {"back": "Return"}}"#).unwrap();
        assert_eq!(common.merge(game), Err(Fault::Twice("action.back".into())));
    }

    #[test]
    fn a_translation_is_held_to_english() {
        let en = Catalog::from_json(r#"{"done": "{{what}} done.", "bye": "Bye"}"#).unwrap();
        let es = Catalog::from_json(r#"{"done": "{{cosa}} hecho.", "gone": "Ido"}"#).unwrap();
        assert_eq!(
            es.check_against(&en),
            vec![
                Fault::Slot {
                    key: "done".into(),
                    slot: "cosa".into()
                },
                Fault::Dropped {
                    key: "done".into(),
                    slot: "what".into()
                },
                Fault::Stale("gone".into()),
            ]
        );
    }

    #[test]
    fn a_plural_form_is_held_to_its_english_family() {
        let en = Catalog::from_json(
            r#"{"found_one": "One match in {{bag}}", "found_other": "Matches: {{n}}"}"#,
        )
        .unwrap();
        let es = Catalog::from_json(
            r#"{"found_one": "{{count}} en {{n}}", "found_many": "{{count}} de {{bag}}", "found_few": "{{cosa}}", "lost_one": "x"}"#,
        )
        .unwrap();
        assert_eq!(
            es.check_against(&en),
            vec![
                Fault::Slot {
                    key: "found_few".into(),
                    slot: "cosa".into()
                },
                Fault::Stale("lost_one".into()),
            ]
        );
    }

    #[test]
    fn an_english_family_needs_other_and_its_own_name() {
        let en = Catalog::from_json(
            r#"{"a_one": "a", "a_other": "as", "b_one": "b", "c": "c", "c_other": "cs"}"#,
        )
        .unwrap();
        assert_eq!(
            en.check_plurals(),
            vec![Fault::NoOther("b".into()), Fault::Both("c".into())]
        );
    }

    #[test]
    fn nested_and_dotted_keys_cannot_overwrite_each_other() {
        let source = r#"{"help":{"run":"Run"},"help.run":"Sprint"}"#;
        assert_eq!(
            Catalog::from_json(source),
            Err(Fault::Twice("help.run".into()))
        );
    }
}
