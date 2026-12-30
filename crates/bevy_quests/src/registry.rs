use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use prost::Message;

use crate::proto::quest;

/// Stable numeric identifier for a quest, derived from its ref.
///
/// Used as a lightweight key for cross-system references (quest logs,
/// network packets, save files). The full quest data lives in [`QuestDb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ProtoQuestId(pub u64);

impl ProtoQuestId {
    /// Create an id from a quest ref by FNV-1a, the same in every build:
    /// std's `DefaultHasher` is free to change between Rust releases.
    pub fn from_ref(r: &str) -> Self {
        let hash = r.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(hash)
    }
}

/// Every quest of a registry, decoded once and borrowed from after: lookups
/// by [`ProtoQuestId`], ref or ULID hash a number or the borrowed text, and
/// what they find is a reference into the one copy.
#[derive(Resource, Default)]
pub struct QuestDb {
    /// In the order they came, which a baked registry gives by ref.
    quests: Vec<(ProtoQuestId, quest::Quest)>,
    display_titles: HashMap<ProtoQuestId, &'static str>,
    at: HashMap<ProtoQuestId, u32>,
    by_ulid: HashMap<u128, u32>,
    chains: Vec<quest::QuestChain>,
}

impl QuestDb {
    /// Build the registry from a decoded proto `QuestRegistry`.
    pub fn from_proto(registry: quest::QuestRegistry) -> Self {
        let mut db = Self {
            quests: Vec::with_capacity(registry.quests.len()),
            ..Default::default()
        };
        for quest in registry.quests {
            db.insert(quest);
        }
        db.chains = registry.chains;
        db
    }

    /// Build from a proto-encoded binary (e.g. embedded asset or network payload).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, prost::DecodeError> {
        let registry = quest::QuestRegistry::decode(bytes)?;
        Ok(Self::from_proto(registry))
    }

    /// Build from the Astro `/api/questdb.json` response.
    ///
    /// This handles the string-enum to i32 conversion and Astro-specific
    /// field mapping automatically.
    pub fn from_json(json_str: &str) -> Result<Self, crate::json::JsonLoadError> {
        let quests = crate::json::parse_questdb_json(json_str)?;
        let mut db = Self::default();
        for quest in quests {
            db.insert(quest);
        }
        Ok(db)
    }

    /// Insert a single quest, in place of one of the same ref.
    ///
    /// # Panics
    ///
    /// If two refs hash to one id, which would have one quest's save read as
    /// the other's.
    pub fn insert(&mut self, quest: quest::Quest) {
        let id = ProtoQuestId::from_ref(&quest.r#ref);
        let key = |quest: &quest::Quest| {
            quest.id.as_ref().and_then(|id| {
                <[u8; 16]>::try_from(id.value.as_slice())
                    .ok()
                    .map(u128::from_be_bytes)
            })
        };
        let ulid = key(&quest);
        let at = match self.at.get(&id) {
            Some(&at) => {
                let was = &mut self.quests[at as usize].1;
                assert_eq!(was.r#ref, quest.r#ref, "two quest refs hash to one id");
                if let Some(previous) = key(was)
                    && self.by_ulid.get(&previous) == Some(&at)
                {
                    self.by_ulid.remove(&previous);
                }
                *was = quest;
                at
            }
            None => {
                let at = self.quests.len() as u32;
                self.quests.push((id, quest));
                self.at.insert(id, at);
                at
            }
        };
        // Keep the public static title API without leaking on identical reloads.
        let title = &self.quests[at as usize].1.title;
        if self.display_titles.get(&id).copied() != Some(title.as_str()) {
            self.display_titles
                .insert(id, Box::leak(title.clone().into_boxed_str()));
        }
        if let Some(ulid) = ulid {
            self.by_ulid.insert(ulid, at);
        }
    }

    /// Look up a quest by its [`ProtoQuestId`].
    pub fn get(&self, id: ProtoQuestId) -> Option<&quest::Quest> {
        let at = *self.at.get(&id)?;
        Some(&self.quests[at as usize].1)
    }

    /// Look up a quest by its ref (e.g. `"auto-cooker-9000"`).
    pub fn get_by_ref(&self, r: &str) -> Option<&quest::Quest> {
        self.get(self.id_for_ref(r)?)
    }

    /// Look up a quest by its ULID string.
    pub fn get_by_ulid(&self, ulid: &str) -> Option<&quest::Quest> {
        let ulid = ulid::Ulid::from_string(ulid).ok()?;
        let at = *self.by_ulid.get(&ulid.0)?;
        Some(&self.quests[at as usize].1)
    }

    /// Resolve a ref to a [`ProtoQuestId`], hashed rather than looked up.
    pub fn id_for_ref(&self, r: &str) -> Option<ProtoQuestId> {
        let id = ProtoQuestId::from_ref(r);
        self.get(id).filter(|quest| quest.r#ref == r).map(|_| id)
    }

    /// Get the cached display title for a quest.
    pub fn display_title(&self, id: ProtoQuestId) -> &'static str {
        self.display_titles.get(&id).copied().unwrap_or("Unknown")
    }

    /// Find all quests matching a category.
    pub fn find_by_category(&self, category: quest::QuestCategory) -> Vec<&quest::Quest> {
        self.quests()
            .filter(|q| q.category == category as i32)
            .collect()
    }

    /// Find all quests that contain a specific tag.
    pub fn find_by_tag(&self, tag: &str) -> Vec<&quest::Quest> {
        self.quests()
            .filter(|q| q.tags.iter().any(|t| t == tag))
            .collect()
    }

    /// Find all quests given by a specific NPC.
    pub fn find_by_giver_npc(&self, npc_ref: &str) -> Vec<&quest::Quest> {
        self.quests()
            .filter(|q| q.giver_npc_refs.iter().any(|r| r == npc_ref))
            .collect()
    }

    /// The quests a game offers, by its moon project id.
    pub fn find_by_game<'a>(&'a self, game: &'a str) -> impl Iterator<Item = &'a quest::Quest> {
        self.quests()
            .filter(move |q| q.games.iter().any(|g| g == game))
    }

    /// The quests in a zone.
    pub fn find_by_zone(&self, zone_ref: &str) -> Vec<&quest::Quest> {
        self.quests()
            .filter(move |q| q.zone_refs.iter().any(|r| r == zone_ref))
            .collect()
    }

    /// Get all quest chains.
    pub fn chains(&self) -> &[quest::QuestChain] {
        &self.chains
    }

    /// Total number of quests in the registry.
    pub fn len(&self) -> usize {
        self.quests.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.quests.is_empty()
    }

    /// Every quest with its id, in order.
    pub fn iter(&self) -> impl Iterator<Item = (ProtoQuestId, &quest::Quest)> {
        self.quests.iter().map(|(id, quest)| (*id, quest))
    }

    fn quests(&self) -> impl Iterator<Item = &quest::Quest> {
        self.quests.iter().map(|(_, quest)| quest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ref_hashes_to_the_same_id_in_every_build() {
        assert_eq!(ProtoQuestId::from_ref("").0, 0xcbf2_9ce4_8422_2325);
        assert_eq!(ProtoQuestId::from_ref("a").0, 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn replacing_a_quest_retires_only_its_own_ulid() {
        let mut db = QuestDb::default();
        let id = ulid::Ulid(1);
        let make = |name: &str, has_id: bool| quest::Quest {
            r#ref: name.into(),
            id: has_id.then(|| kbve_proto::kbve::r#type::v1::Ulid {
                value: id.0.to_be_bytes().to_vec(),
            }),
            ..Default::default()
        };
        db.insert(make("a", true));
        db.insert(make("a", false));
        assert!(db.get_by_ulid(&id.to_string()).is_none());
        db.insert(make("a", true));
        db.insert(make("b", true));
        db.insert(make("a", false));
        assert_eq!(db.get_by_ulid(&id.to_string()).unwrap().r#ref, "b");
        assert_eq!(db.len(), 2);
        let _: Vec<&quest::Quest> = db.find_by_tag("discordsh");
    }

    #[test]
    fn a_quest_is_found_by_ref_and_ulid_and_not_by_a_ref_it_lacks() {
        let ulid = ulid::Ulid::from_string("01JX26FF6NN1G2FP0WN4GJNGN4").unwrap();
        let db = QuestDb::from_proto(quest::QuestRegistry {
            quests: vec![quest::Quest {
                r#ref: "survivor".into(),
                title: "Survivor".into(),
                id: Some(kbve_proto::kbve::r#type::v1::Ulid {
                    value: ulid.0.to_be_bytes().to_vec(),
                }),
                ..Default::default()
            }],
            ..Default::default()
        });
        let id = db.id_for_ref("survivor").unwrap();
        assert_eq!(db.display_title(id), "Survivor");
        assert!(std::ptr::eq(
            db.get_by_ulid(&ulid.to_string()).unwrap(),
            db.get(id).unwrap()
        ));
        assert!(db.id_for_ref("slime-slayer").is_none());
    }

    #[test]
    fn a_game_finds_only_the_quests_it_offers() {
        let quest = |r: &str, games: &[&str]| quest::Quest {
            r#ref: r.into(),
            title: r.into(),
            games: games.iter().map(|g| g.to_string()).collect(),
            ..Default::default()
        };
        let db = QuestDb::from_proto(quest::QuestRegistry {
            quests: vec![
                quest("ours", &["rentearth"]),
                quest("shared", &["rareicon", "rentearth"]),
                quest("theirs", &["rareicon"]),
            ],
            ..Default::default()
        });
        let found: Vec<_> = db
            .find_by_game("rentearth")
            .map(|q| q.r#ref.as_str())
            .collect();
        assert_eq!(found, ["ours", "shared"]);
    }
}
