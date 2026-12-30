//! A line said aloud as a key and the slots it fills, so each hearer reads it
//! in their own locale.

use std::collections::HashMap;

use kbve_proto::kbve::npc::v1::NpcRegistry;
use kbve_registry::translations::key;
use once_cell::race::OnceBox;
use prost::Message;

/// A line said aloud: a row's flavour line, or a key of `game.rareicon.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// Its catalog key.
    pub key: String,
    /// Each slot it fills, by name.
    pub args: Vec<(String, String)>,
}

impl Line {
    /// `key`, with no slots filled.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            args: Vec::new(),
        }
    }

    /// The `at`th of the `npc` row's `trigger` lines, keyed as its translations are.
    pub fn row(npc: &str, trigger: &str, at: usize) -> Self {
        Self::new(row_key(npc, trigger, at))
    }

    /// `slot` filled with `value`.
    #[must_use]
    pub fn with(mut self, slot: &str, value: impl ToString) -> Self {
        self.args.push((slot.to_string(), value.to_string()));
        self
    }
}

fn row_key(npc: &str, trigger: &str, at: usize) -> String {
    key("npcdb", npc, &format!("flavor_text.{trigger}.{at}"))
}

/// Every creature row's flavour lines in English, by key.
fn row_lines() -> &'static HashMap<String, String> {
    static LINES: OnceBox<HashMap<String, String>> = OnceBox::new();
    LINES.get_or_init(|| {
        let registry =
            NpcRegistry::decode(kbve_registry::NPCDB).expect("the baked creature registry decodes");
        let mut lines = HashMap::new();
        for npc in registry.npcs {
            let mut said: HashMap<String, usize> = HashMap::new();
            for pool in npc.flavor_text {
                for message in pool.messages {
                    let at = said.entry(pool.trigger.clone()).or_default();
                    lines.insert(row_key(&npc.r#ref, &pool.trigger, *at), message);
                    *at += 1;
                }
            }
        }
        Box::new(lines)
    })
}

/// A row line `key` in `locale`'s words, its `{slot}`s filled from `args`;
/// `None` for a key no row gives.
pub fn row_said(key: &str, args: &[(String, String)], locale: &str) -> Option<String> {
    let english = row_lines().get(key)?;
    let mut said = crate::translated::or(locale, key, english).to_string();
    for (slot, value) in args {
        said = said.replace(&format!("{{{slot}}}"), value);
    }
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_line_reads_as_its_row_has_it_with_its_slots_filled() {
        let (key, english) = row_lines()
            .iter()
            .find(|(key, line)| key.contains(".kin.") && line.contains("{kin}"))
            .expect("some row has a kin line naming a housemate");
        let said = row_said(key, &[("kin".into(), "Ada".into())], "en").unwrap();
        assert_eq!(said, english.replace("{kin}", "Ada"));
        assert_eq!(row_said("say.watch.lost", &[], "en"), None);
    }
}
