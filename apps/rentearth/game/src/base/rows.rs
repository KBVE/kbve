//! The baked db registries, each decoded once for the whole process.

use std::collections::HashMap;
use std::sync::OnceLock;

use kbve_proto::kbve::common::v1::extension;
use kbve_proto::kbve::dialogue::v1::DialogueRegistry;
use kbve_proto::kbve::item::v1::ItemRegistry;
use kbve_proto::kbve::map::v1::MapRegistry;
use kbve_proto::kbve::npc::v1::{Npc, NpcRegistry};
use kbve_proto::kbve::profession::v1::ProfessionRegistry;
use kbve_proto::kbve::vehicle::v1::VehicleRegistry;
use prost::Message;

macro_rules! rows {
    ($($name:ident: $registry:ty = $bytes:ident;)*) => {$(
        pub fn $name() -> &'static $registry {
            static ROWS: OnceLock<$registry> = OnceLock::new();
            ROWS.get_or_init(|| {
                <$registry>::decode(kbve_registry::$bytes)
                    .expect(concat!("kbve-registry's ", stringify!($bytes), " decodes"))
            })
        }
    )*};
}

/// RentEarth's quests of `docs/questdb`, and no other game's.
pub fn quests() -> &'static bevy_quests::QuestDb {
    static ROWS: OnceLock<bevy_quests::QuestDb> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut registry = bevy_quests::QuestRegistry::decode(kbve_registry::QUESTDB)
            .expect("kbve-registry's QUESTDB decodes");
        registry
            .quests
            .retain(|quest| quest.games.iter().any(|game| game == crate::GAME));
        registry
            .chains
            .retain(|chain| chain.games.iter().any(|game| game == crate::GAME));
        bevy_quests::QuestDb::from_proto(registry)
    })
}

/// An npcdb row by its ref.
pub fn npc(r: &str) -> Option<&'static Npc> {
    static AT: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let rows = &npcs().npcs;
    let at = AT.get_or_init(|| {
        rows.iter()
            .enumerate()
            .map(|(at, npc)| (npc.r#ref.as_str(), at))
            .collect()
    });
    at.get(r).map(|&at| &rows[at])
}

/// An npcdb row's type flags, none for a ref it lacks.
pub fn npc_flags(r: &str) -> i32 {
    npc(r).map_or(0, |npc| npc.type_flags)
}

/// A string an npcdb row's extensions keep under `key`.
pub fn said<'a>(npc: &'a Npc, key: &str) -> Option<&'a str> {
    let found = npc.extensions.iter().find(|e| e.key == key)?;
    match found.value.as_ref()? {
        extension::Value::StringValue(said) => Some(said.as_str()),
        _ => None,
    }
}

rows! {
    dialogues: DialogueRegistry = DIALOGUEDB;
    items: ItemRegistry = ITEMDB;
    maps: MapRegistry = MAPDB;
    npcs: NpcRegistry = NPCDB;
    professions: ProfessionRegistry = PROFESSIONDB;
    vehicles: VehicleRegistry = VEHICLEDB;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registry_decodes_and_is_the_same_one_each_time() {
        assert!(!dialogues().graphs.is_empty());
        assert!(!items().items.is_empty());
        assert!(!maps().object_defs.is_empty());
        assert!(!npcs().npcs.is_empty());
        assert!(!professions().professions.is_empty());
        assert!(!vehicles().vehicles.is_empty());
        assert!(std::ptr::eq(npcs(), npcs()));
        assert!(npc("rentearth-lucky").is_some_and(|npc| npc.name == "Lucky"));
        assert!(npc("nobody").is_none());
        assert!(std::ptr::eq(quests(), quests()));
        assert!(quests().get_by_ref("rentearth-zero-hour").is_some());
        assert!(
            quests().get_by_ref("survivor").is_none(),
            "discordsh's stay out"
        );
    }
}
