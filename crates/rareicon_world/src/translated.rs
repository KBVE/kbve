//! A row's words in the player's language, over the row's English. The
//! locale is a code as `schemas/i18n/locales/locales.json` names it; one with
//! no translation for a field reads the row as written.

use std::collections::HashMap;

use kbve_proto::kbve::npc::v1::NpcRegistry;
use kbve_registry::ItemKey;
use kbve_registry::translations::{Translations, key};
use once_cell::race::OnceBox;
use prost::Message;

use crate::items;

/// The baked catalogs, read once.
pub fn rows() -> &'static Translations {
    static ROWS: OnceBox<Translations> = OnceBox::new();
    ROWS.get_or_init(|| Box::new(Translations::baked()))
}

/// What `locale` says under `key`, or `english`.
pub fn or<'a>(locale: &str, key: &str, english: &'a str) -> &'a str {
    rows().or(locale, key, english)
}

/// An item's name.
pub fn item_name(item: ItemKey, locale: &str) -> &'static str {
    let row = items::get(item);
    or(locale, &key("itemdb", &row.r#ref, "name"), &row.name)
}

/// An item's description, where either the row or the locale has one.
pub fn item_description(item: ItemKey, locale: &str) -> Option<&'static str> {
    let row = items::get(item);
    rows()
        .get(locale, &key("itemdb", &row.r#ref, "description"))
        .or(row.description.as_deref())
}

/// A creature's name, by its `docs/npcdb` ref.
pub fn npc_name(slug: &str, locale: &str) -> Option<&'static str> {
    static NAMES: OnceBox<HashMap<String, String>> = OnceBox::new();
    let names = NAMES.get_or_init(|| {
        Box::new(
            NpcRegistry::decode(kbve_registry::NPCDB)
                .expect("the baked creature registry decodes")
                .npcs
                .into_iter()
                .map(|npc| (npc.r#ref, npc.name))
                .collect(),
        )
    });
    let english = names.get(slug)?;
    Some(or(locale, &key("npcdb", slug, "name"), english))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::item;

    #[test]
    fn a_translated_row_reads_in_its_locale_and_english_beneath() {
        assert_eq!(
            item_name(item::IRON_SKIN_POTION, "es"),
            "Poción de Piel de Hierro"
        );
        assert_eq!(item_name(item::IRON_SKIN_POTION, "en"), "Iron Skin Potion");
        assert_eq!(item_name(item::STONE, "es"), items::get(item::STONE).name);
        assert_eq!(npc_name("cleric", "es"), Some("Clériga"));
        assert_eq!(npc_name("cleric", "pt"), Some("Cleric"));
        assert_eq!(npc_name("no-such-creature", "es"), None);
        assert!(item_description(item::IRON_SKIN_POTION, "ja").is_some());
    }
}
