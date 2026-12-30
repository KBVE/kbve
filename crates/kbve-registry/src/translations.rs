//! The `i18n:` block a row carries -- its words in other languages -- baked as
//! one flat catalog per locale under `data/i18n/`, beside the English
//! registries, which stay as they are.
//!
//! A key is the table, the row's ref, and the field as English has it:
//! `itemdb.iron-skin-potion.name`, `npcdb.aetherfang.abilities.bite.name`,
//! `dialoguedb.cleric.nodes.greet.texts.0`,
//! `dialoguedb.cleric.nodes.menu.choices.ask_here.label`. Nodes, choices,
//! abilities and flavour lines are named by their id or trigger rather than
//! their place in a list, so a row reordered keeps its translations.
//!
//! Each locale is a [`kbve_i18n::Catalog`] file, the same shape as
//! `schemas/i18n`'s, so the code catalogs and the row ones are read, filled
//! and held to English by one reader.

use std::collections::BTreeMap;
use std::path::Path;

use kbve_i18n::Catalog;
use kbve_proto::kbve::dialogue::v1::DialogueRegistry;
use kbve_proto::kbve::item::v1::ItemRegistry;
use kbve_proto::kbve::npc::v1::NpcRegistry;

use crate::front::Front;
use crate::{Fault, rows};

/// Every locale a row may carry, as `schemas/i18n/locales/locales.json` lists
/// them, English aside: English is the row itself.
pub const LOCALES: [&str; 4] = ["es", "hi", "pt", "ja"];

/// Each locale's baked catalog, as committed under `data/i18n/`.
pub const BAKED: [(&str, &str); 4] = [
    ("es", include_str!("../data/i18n/es.json")),
    ("hi", include_str!("../data/i18n/hi.json")),
    ("pt", include_str!("../data/i18n/pt.json")),
    ("ja", include_str!("../data/i18n/ja.json")),
];

/// The tables whose rows are read for translations, in the order baked.
pub const TABLES: [&str; 3] = ["dialoguedb", "itemdb", "npcdb"];

/// What each locale says, key by key.
pub type Overlay = BTreeMap<String, BTreeMap<String, String>>;

/// The key of `field` on the `table` row `r#ref`.
pub fn key(table: &str, r#ref: &str, field: &str) -> String {
    format!("{table}.{ref}.{field}")
}

/// The key of a dialogue node's `at`th line.
pub fn node_text(graph: &str, node: &str, at: usize) -> String {
    key("dialoguedb", graph, &format!("nodes.{node}.texts.{at}"))
}

/// The key of a dialogue choice's label.
pub fn choice_label(graph: &str, node: &str, choice: &str) -> String {
    key(
        "dialoguedb",
        graph,
        &format!("nodes.{node}.choices.{choice}.label"),
    )
}

/// Every key the English rows give, with its text: what a translation may
/// name, and what its slots are held to.
pub fn english(
    dialogues: &DialogueRegistry,
    npcs: &NpcRegistry,
    items: &ItemRegistry,
) -> Result<Catalog, Fault> {
    let mut english = Catalog::default();
    let mut put = |r#ref: &str, at: String, text: Option<&str>| -> Result<(), Fault> {
        match text.filter(|text| !text.is_empty()) {
            Some(text) => english
                .insert(at.clone(), text)
                .map_err(|why| Fault::Malformed(r#ref.to_string(), at, why.to_string())),
            None => Ok(()),
        }
    };
    for graph in &dialogues.graphs {
        let row = |field: &str| key("dialoguedb", &graph.r#ref, field);
        put(&graph.r#ref, row("name"), Some(&graph.name))?;
        put(
            &graph.r#ref,
            row("description"),
            graph.description.as_deref(),
        )?;
        for node in &graph.nodes {
            let node_key = |field: &str| row(&format!("nodes.{}.{field}", node.id));
            for (at, text) in node.texts.iter().enumerate() {
                put(&graph.r#ref, node_key(&format!("texts.{at}")), Some(text))?;
            }
            put(
                &graph.r#ref,
                node_key("speaker_override"),
                node.speaker_override.as_deref(),
            )?;
            for choice in &node.choices {
                let choice_key = |field: &str| node_key(&format!("choices.{}.{field}", choice.id));
                put(&graph.r#ref, choice_key("label"), Some(&choice.label))?;
                put(
                    &graph.r#ref,
                    choice_key("description"),
                    choice.description.as_deref(),
                )?;
            }
        }
    }
    for npc in &npcs.npcs {
        let row = |field: &str| key("npcdb", &npc.r#ref, field);
        put(&npc.r#ref, row("name"), Some(&npc.name))?;
        put(&npc.r#ref, row("title"), npc.title.as_deref())?;
        put(&npc.r#ref, row("description"), npc.description.as_deref())?;
        put(&npc.r#ref, row("lore"), npc.lore.as_deref())?;
        for ability in &npc.abilities {
            let field = |f: &str| row(&format!("abilities.{}.{f}", ability.id));
            put(&npc.r#ref, field("name"), Some(&ability.name))?;
            put(
                &npc.r#ref,
                field("description"),
                ability.description.as_deref(),
            )?;
        }
        let mut said: BTreeMap<&str, usize> = BTreeMap::new();
        for pool in &npc.flavor_text {
            for message in &pool.messages {
                let at = said.entry(pool.trigger.as_str()).or_default();
                put(
                    &npc.r#ref,
                    row(&format!("flavor_text.{}.{at}", pool.trigger)),
                    Some(message),
                )?;
                *at += 1;
            }
        }
    }
    for item in &items.items {
        let row = |field: &str| key("itemdb", &item.r#ref, field);
        put(&item.r#ref, row("name"), Some(&item.name))?;
        put(&item.r#ref, row("title"), item.title.as_deref())?;
        put(&item.r#ref, row("description"), item.description.as_deref())?;
        put(&item.r#ref, row("lore"), item.lore.as_deref())?;
    }
    Ok(english)
}

/// Fields the flat reading files under `sidebar` when they follow it, so the
/// registry has them as nothing though the row writes them; see
/// [`Front::nested`].
const MISFILED: [&str; 2] = ["description", "lore"];

/// Every row's translations in the tables under `docs`, each held to
/// `english`.
pub fn read(docs: &Path, english: &Catalog) -> Result<Overlay, Fault> {
    let mut overlay: Overlay = LOCALES
        .iter()
        .map(|locale| (locale.to_string(), BTreeMap::new()))
        .collect();
    for table in TABLES {
        for (name, text) in rows(&docs.join(table))? {
            let row = Front::nested(&text);
            if row.flag("drafted") == Some(true) {
                continue;
            }
            let mut english = english.clone();
            if table != "dialoguedb" {
                for field in MISFILED {
                    let at = key(table, &name, field);
                    if let Some(text) = row.get(field).filter(|_| english.get(&at).is_none()) {
                        english.insert(at, text).map_err(|why| {
                            Fault::Malformed(name.clone(), field.into(), why.to_string())
                        })?;
                    }
                }
            }
            read_row(table, &name, &row, &english, &mut overlay)?;
        }
    }
    Ok(overlay)
}

/// One row's `i18n:` block into `overlay`. A key that names nothing English
/// has, or a translation whose slots are not English's, is refused: either is
/// a line nobody will ever see in that language, and the row reads as
/// translated.
pub fn read_row(
    table: &str,
    name: &str,
    row: &Front,
    english: &Catalog,
    overlay: &mut Overlay,
) -> Result<(), Fault> {
    let mut written: BTreeMap<&str, Catalog> = BTreeMap::new();
    for said in row.keys() {
        let Some(rest) = said.strip_prefix("i18n.") else {
            continue;
        };
        let Some((locale, field)) = rest.split_once('.') else {
            continue;
        };
        if !LOCALES.contains(&locale) {
            return Err(Fault::Uncodified(
                name.to_string(),
                "i18n".into(),
                locale.to_string(),
            ));
        }
        let mut at = key(table, name, field);
        // One line written bare where English writes a list of one.
        if english.get(&at).is_none() && english.get(&format!("{at}.0")).is_some() {
            at.push_str(".0");
        }
        let text = row.get(said).unwrap_or_default();
        written
            .entry(locale)
            .or_default()
            .insert(at, text)
            .map_err(|why| Fault::Malformed(name.to_string(), said.to_string(), why.to_string()))?;
    }
    for (locale, catalog) in written {
        if let Some(fault) = catalog.check_against(english).into_iter().next() {
            return Err(Fault::Malformed(
                name.to_string(),
                format!("i18n.{locale}"),
                fault.to_string(),
            ));
        }
        let into = overlay.entry(locale.to_string()).or_default();
        for at in catalog.keys() {
            let text = catalog.get(at).unwrap_or_default();
            into.insert(at.to_string(), text.to_string());
        }
    }
    Ok(())
}

/// One locale's overlay as the file it is baked to.
pub fn json(said: &BTreeMap<String, String>) -> String {
    let mut out = serde_json::to_string_pretty(said).expect("strings to strings always encode");
    out.push('\n');
    out
}

/// The baked catalogs, each over English.
#[derive(Debug, Clone)]
pub struct Translations(Vec<(&'static str, Catalog)>);

impl Translations {
    /// Reads [`BAKED`].
    pub fn baked() -> Self {
        Self(
            BAKED
                .iter()
                .map(|(locale, file)| {
                    let catalog = Catalog::from_json(file)
                        .unwrap_or_else(|why| panic!("data/i18n/{locale}.json: {why}"));
                    (*locale, catalog)
                })
                .collect(),
        )
    }

    /// What `locale` says under `key`, if it says anything.
    pub fn get(&self, locale: &str, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(code, _)| *code == locale)
            .and_then(|(_, catalog)| catalog.get(key))
    }

    /// What `locale` says under `key`, or the row's `english` where it does
    /// not.
    pub fn or<'a>(&'a self, locale: &str, key: &str, english: &'a str) -> &'a str {
        self.get(locale, key).unwrap_or(english)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialoguedb;

    const CLERK: &str = "---\nref: 'clerk'\nid: '01M2GQ1SW7XQXHNF6G0Z7KJ7MP'\nname: 'Clerk'\n\
         i18n:\n  es:\n{es}\
         entries:\n- node_id: 'greet'\n  priority: 0\nnodes:\n\
         - id: 'greet'\n  kind: 'line'\n  texts:\n    - 'Well met, {{player}}.'\n  \
         next_node_id: 'menu'\n\
         - id: 'menu'\n  kind: 'choice'\n  texts:\n    - 'Well?'\n  choices:\n    \
         - id: 'bye'\n      label: 'Goodbye.'\n      next_node_id: 'end'\n\
         - id: 'end'\n  kind: 'end'\n---\n";

    fn clerk(es: &str) -> (Front, Catalog) {
        let text = CLERK.replace("{es}", es);
        let row = Front::nested(&text);
        let graph = dialoguedb::read_row("clerk", &row).unwrap();
        let dialogues = DialogueRegistry {
            meta: None,
            graphs: vec![graph],
        };
        let english = english(
            &dialogues,
            &NpcRegistry::default(),
            &ItemRegistry::default(),
        )
        .unwrap();
        (row, english)
    }

    fn read(es: &str) -> Result<Overlay, Fault> {
        let (row, english) = clerk(es);
        let mut overlay = Overlay::new();
        read_row("dialoguedb", "clerk", &row, &english, &mut overlay).map(|()| overlay)
    }

    #[test]
    fn a_line_and_a_label_are_keyed_by_node_and_choice() {
        let overlay = read(
            "    nodes:\n      greet:\n        texts: 'Bien hallado, {{player}}.'\n      \
             menu:\n        choices:\n          bye:\n            label: 'Adiós.'\n",
        )
        .unwrap();
        let es = &overlay["es"];
        assert_eq!(
            es[&node_text("clerk", "greet", 0)],
            "Bien hallado, {{player}}."
        );
        assert_eq!(es[&choice_label("clerk", "menu", "bye")], "Adiós.");
    }

    #[test]
    fn a_node_or_choice_that_is_not_there_is_refused() {
        assert!(read("    nodes:\n      gone:\n        texts: 'Ido.'\n").is_err());
        assert!(
            read("    nodes:\n      menu:\n        choices:\n          stay:\n            label: 'No.'\n")
                .is_err()
        );
        assert!(
            read("    title: 'Escribano'\n").is_err(),
            "a field it has not"
        );
    }

    #[test]
    fn a_translation_must_fill_the_slots_english_does() {
        assert!(read("    nodes:\n      greet:\n        texts: 'Bien hallado.'\n").is_err());
        assert!(
            read("    nodes:\n      greet:\n        texts: 'Hola, {{nombre}} {{player}}.'\n")
                .is_err()
        );
    }

    #[test]
    fn a_locale_nobody_reads_is_refused() {
        let (_, english) = clerk("");
        let row = Front::nested(
            &CLERK
                .replace("{es}", "    name: 'x'\n")
                .replace("  es:", "  sp:"),
        );
        let mut overlay = Overlay::new();
        assert!(matches!(
            read_row("dialoguedb", "clerk", &row, &english, &mut overlay),
            Err(Fault::Uncodified(_, _, said)) if said == "sp"
        ));
    }

    #[test]
    fn a_missing_translation_falls_back_to_the_row() {
        let rows = Translations::baked();
        assert_eq!(
            rows.or("es", "itemdb.no-such-row.name", "Nothing"),
            "Nothing"
        );
        assert_eq!(
            rows.or("xx", "itemdb.no-such-row.name", "Nothing"),
            "Nothing"
        );
    }
}
