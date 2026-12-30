use std::collections::HashMap;

use prost::Message;

use crate::proto::Rarity;
use crate::proto::item;

/// Stable numeric identifier for an item, derived from its ref.
///
/// Used as a lightweight key for cross-system references (inventory slots,
/// network packets, save files). The full item data lives in [`ItemDb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ProtoItemId(pub u64);

impl ProtoItemId {
    /// Create an id from an item ref using a stable hash.
    pub fn from_ref(r: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        r.hash(&mut h);
        Self(h.finish())
    }
}

/// Bevy resource holding all proto-defined item data.
///
/// Loaded once at startup from a proto-encoded `ItemRegistry` binary or
/// built programmatically. Provides fast lookups by [`ProtoItemId`], ref,
/// ULID, or type-flag bitmask.
#[derive(Default)]
#[cfg_attr(feature = "bevy", derive(bevy::prelude::Resource))]
pub struct ItemDb {
    by_id: HashMap<ProtoItemId, item::Item>,
    by_ref: HashMap<String, ProtoItemId>,
    by_ulid: HashMap<String, ProtoItemId>,
    display_names: HashMap<ProtoItemId, &'static str>,
}

impl ItemDb {
    /// Build the registry from a decoded proto `ItemRegistry`.
    pub fn from_proto(registry: item::ItemRegistry) -> Self {
        let mut db = Self::default();
        for item in registry.items {
            db.insert(item);
        }
        db
    }

    /// Build from a proto-encoded binary (e.g. embedded asset or network payload).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, prost::DecodeError> {
        let registry = item::ItemRegistry::decode(bytes)?;
        Ok(Self::from_proto(registry))
    }

    /// Build from the Astro `/api/itemdb.json` response.
    ///
    /// This handles the string-enum to i32 conversion and Astro-specific
    /// field mapping automatically.
    pub fn from_json(json_str: &str) -> Result<Self, crate::json::JsonLoadError> {
        let items = crate::json::parse_itemdb_json(json_str)?;
        let mut db = Self::default();
        for item in items {
            db.insert(item);
        }
        Ok(db)
    }

    /// Insert a single item into the registry.
    pub fn insert(&mut self, item: item::Item) {
        let id = ProtoItemId::from_ref(&item.r#ref);
        if let Some(previous) = self.by_id.get(&id)
            && let Some(old) = kbve_proto::ulid_text(previous.id.as_ref())
            && self.by_ulid.get(&old) == Some(&id)
        {
            self.by_ulid.remove(&old);
        }
        if self.display_names.get(&id).copied() != Some(item.name.as_str()) {
            self.display_names
                .insert(id, Box::leak(item.name.clone().into_boxed_str()));
        }
        self.by_ref.insert(item.r#ref.clone(), id);
        if let Some(ulid) = kbve_proto::ulid_text(item.id.as_ref()) {
            self.by_ulid.insert(ulid, id);
        }
        self.by_id.insert(id, item);
    }

    /// Look up an item by its [`ProtoItemId`].
    pub fn get(&self, id: ProtoItemId) -> Option<&item::Item> {
        self.by_id.get(&id)
    }

    /// Look up an item by its ref (e.g. `"fire-flask"`).
    pub fn get_by_ref(&self, r: &str) -> Option<&item::Item> {
        let id = self.by_ref.get(r)?;
        self.by_id.get(id)
    }

    /// Look up an item by its ULID string.
    pub fn get_by_ulid(&self, ulid: &str) -> Option<&item::Item> {
        let id = self.by_ulid.get(ulid)?;
        self.by_id.get(id)
    }

    /// Resolve a ref to a [`ProtoItemId`].
    pub fn id_for_ref(&self, r: &str) -> Option<ProtoItemId> {
        self.by_ref.get(r).copied()
    }

    /// Get the cached display name for an item.
    pub fn display_name(&self, id: ProtoItemId) -> &'static str {
        self.display_names.get(&id).copied().unwrap_or("Unknown")
    }

    /// Get the max stack size for an item. Missing or negative limits default to 1.
    pub fn max_stack(&self, id: ProtoItemId) -> u32 {
        self.by_id
            .get(&id)
            .and_then(|i| i.max_stack)
            .and_then(|s| u32::try_from(s).ok())
            .unwrap_or(1)
    }

    /// Find all items matching a type-flag bitmask.
    pub fn find_by_type_flags(&self, flags: i32) -> Vec<&item::Item> {
        self.by_id
            .values()
            .filter(|item| item.type_flags & flags == flags)
            .collect()
    }

    /// Find all items matching a rarity tier.
    pub fn find_by_rarity(&self, rarity: Rarity) -> Vec<&item::Item> {
        self.by_id
            .values()
            .filter(|item| item.rarity == rarity as i32)
            .collect()
    }

    /// Total number of items in the registry.
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Whether the registry is empty.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Iterate over all items.
    pub fn iter(&self) -> impl Iterator<Item = (ProtoItemId, &item::Item)> {
        self.by_id.iter().map(|(&id, item)| (id, item))
    }
}

#[test]
fn replacing_an_item_retires_only_its_own_ulid() {
    let mut db = ItemDb::default();
    let make = |name: &str, identified: bool| item::Item {
        r#ref: name.into(),
        id: identified.then(|| kbve_proto::kbve::r#type::v1::Ulid { value: vec![1; 16] }),
        ..Default::default()
    };
    let ore = make("ore", true);
    let key = kbve_proto::ulid_text(ore.id.as_ref()).unwrap();
    db.insert(ore);
    db.insert(make("ore", false));
    assert!(db.get_by_ulid(&key).is_none());
    db.insert(make("ore", true));
    db.insert(make("bar", true));
    db.insert(make("ore", false));
    assert_eq!(db.get_by_ulid(&key).unwrap().r#ref, "bar");
}

#[test]
fn negative_stack_limits_never_become_large_unsigned_capacities() {
    let mut db = ItemDb::default();
    db.insert(item::Item {
        r#ref: "ore".into(),
        max_stack: Some(-1),
        ..Default::default()
    });
    assert_eq!(db.max_stack(ProtoItemId::from_ref("ore")), 1);
}
