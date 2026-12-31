//! The Steam Inventory schema, worked out from `docs/itemdb`: one itemdef per
//! cosmetic row, at the row's own key.
//!
//! Steamworks takes the schema as a file pasted into *Community → Inventory
//! Service*, so the file is committed beside the depots and the test below
//! fails when it is behind the tables. An itemdef id is never reused once it
//! is live, which a row's key already promises.

// Nothing at runtime asks for the schema; the test that writes it out does.
#![cfg_attr(not(test), allow(dead_code))]

use kbve_proto::kbve::common::v1::Rarity;
use kbve_proto::kbve::item::v1::Item;
use kbve_registry::translations::{self, Translations};
use rareicon_world::items;
use serde_json::{Map, Value, json};

/// The locales the tables are translated into, as Steam names a language.
/// Steam has no Hindi.
const SPOKEN: [(&str, &str); 3] = [("es", "spanish"), ("pt", "portuguese"), ("ja", "japanese")];

/// Steam's own ceiling for an itemdef that is not a workshop item.
const MOST: i32 = 1_000_000;

pub fn schema() -> Value {
    let said = Translations::baked();
    let items: Vec<Value> = items::cosmetics()
        .into_iter()
        .map(|key| itemdef(items::get(key), &said))
        .collect();
    // An inventory belongs to one app, and the demo is another.
    json!({ "appid": crate::facts::STEAM_FULL, "items": items })
}

fn itemdef(row: &Item, said: &Translations) -> Value {
    assert!(
        (1..MOST).contains(&row.key),
        "{}: steam takes no itemdef at {}",
        row.r#ref,
        row.key
    );
    let mut def = Map::new();
    def.insert("itemdefid".into(), json!(row.key));
    def.insert("type".into(), json!("item"));
    def.insert("name".into(), json!(row.name));
    let about = row.description.as_deref().map(str::trim).unwrap_or("");
    if !about.is_empty() {
        def.insert("description".into(), json!(about));
    }
    for (locale, language) in SPOKEN {
        for field in ["name", "description"] {
            let key = translations::key("itemdb", &row.r#ref, field);
            if let Some(told) = said.get(locale, &key) {
                def.insert(format!("{field}_{language}"), json!(told.trim()));
            }
        }
    }
    def.insert("tags".into(), json!(tags(row)));
    // Off unless the row says so; never marketable, because the market takes
    // money for a picture whose licence was read for a game and not a sale.
    def.insert("tradable".into(), json!(row.tradeable == Some(true)));
    def.insert("marketable".into(), json!(false));
    def.insert("auto_stack".into(), json!(row.stackable == Some(true)));
    // Steam fetches the picture itself, so only an address it can reach.
    if let Some(img) = row.img.as_deref().filter(|img| img.starts_with("https://")) {
        def.insert("icon_url".into(), json!(img));
    }
    Value::Object(def)
}

fn tags(row: &Item) -> String {
    let rarity = Rarity::try_from(row.rarity).unwrap_or(Rarity::Unspecified);
    let rarity = rarity.as_str_name().trim_start_matches("RARITY_");
    format!("rarity:{}", rarity.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/steam/itemdefs.json");

    #[test]
    fn steam_is_given_the_cosmetics_the_tables_hold() {
        let stated = serde_json::to_string_pretty(&schema()).expect("a schema serialises") + "\n";
        if std::env::var("RAREICON_ITEMDEFS").as_deref() == Ok("write") {
            std::fs::write(FILE, &stated).unwrap_or_else(|e| panic!("{FILE}: {e}"));
            return;
        }
        let committed = std::fs::read_to_string(FILE).unwrap_or_default();
        assert!(
            committed == stated,
            "apps/rareicon/game/steam/itemdefs.json is behind docs/itemdb; run \
             `moon run rareicon:game-itemdefs` and commit the file.\n\nthe tables say:\n{stated}"
        );
    }

    #[test]
    fn a_row_is_an_itemdef_at_its_key_and_off_the_market() {
        let mut row = items::get(items::item::SIGIL_OF_THE_BULWARK).clone();
        row.tradeable = Some(true);
        let def = itemdef(&row, &Translations::baked());

        assert_eq!(def["itemdefid"], json!(row.key));
        assert_eq!(def["name"], json!("Sigil of the Bulwark"));
        assert_eq!(def["tags"], json!("rarity:epic"));
        assert_eq!(def["tradable"], json!(true));
        assert_eq!(def["marketable"], json!(false));
        assert!(def.get("icon_url").is_none());
    }
}
