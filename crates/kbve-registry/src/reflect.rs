//! A row read onto its message by the message's descriptor.
//!
//! The table modules read a row field by field, and a field they do not name
//! never reaches the registry: the proto can grow a field, a row can fill it,
//! the site can render it, and the game and `/api/registry/` still go without.
//! This reads every path of a row against the descriptor instead, so a field
//! the proto has is a field the registry carries, and the hand reader is laid
//! over the result ([`whole`]) for what it is still for -- identity checks,
//! derived keys, values it computes rather than copies.
//!
//! The row speaks the same dialect the proto-zod configs encode: snake_case
//! keys named as the fields are, a ULID as its twenty-six characters, a
//! colour as `#rrggbb`, and an enum by its name without the enum's prefix
//! (`rare` for `RARITY_RARE`).

use std::sync::OnceLock;

use prost::Message;
use prost::bytes::Bytes;
use prost_reflect::{
    DescriptorPool, DynamicMessage, EnumDescriptor, Kind, MapKey, MessageDescriptor,
    ReflectMessage, Value,
};

use crate::Fault;
use crate::front::Front;

pub fn pool() -> &'static DescriptorPool {
    static POOL: OnceLock<DescriptorPool> = OnceLock::new();
    POOL.get_or_init(|| {
        DescriptorPool::decode(kbve_proto::DESCRIPTOR_SET)
            .expect("kbve-proto's descriptor set is what buf wrote")
    })
}

pub fn message(full_name: &str) -> MessageDescriptor {
    pool()
        .get_message_by_name(full_name)
        .unwrap_or_else(|| panic!("{full_name} is not in kbve-proto's descriptor set"))
}

/// The keys a row carries for the page it renders as rather than for what it
/// describes; the site's `IPageKeys`, and `title`, which every page has
/// and only some messages do.
pub const PAGE_KEYS: &[&str] = &[
    "title",
    "template",
    "sidebar",
    "tableOfContents",
    "editUrl",
    "lastUpdated",
    "next",
    "prev",
    "ogTitle",
    "ogDescription",
    "ogImage",
    "jsonld",
    "i18n",
];

/// One row on its message, and what of it found no place.
#[derive(Debug)]
pub struct Reading {
    pub message: DynamicMessage,
    /// Paths with no field to land in.
    pub unread: Vec<String>,
    /// Paths with a field whose type the value cannot be: path, and why.
    pub refused: Vec<(String, String)>,
}

enum Miss {
    Unread,
    Refused(String),
}

impl Reading {
    /// Refuses a row with a value its field cannot hold, or a path outside
    /// the page keys that the message has no field for: either is a row
    /// that says something no reader of the registry will ever hear.
    pub fn check(&self, row: &str) -> Result<(), Fault> {
        if let Some((path, why)) = self.refused.first() {
            return Err(Fault::Malformed(row.to_string(), path.clone(), why.clone()));
        }
        let stray = self.unread.iter().find(|path| {
            let top = path.split('.').next().unwrap_or_default();
            !PAGE_KEYS.contains(&top)
        });
        if let Some(path) = stray {
            return Err(Fault::Malformed(
                row.to_string(),
                path.clone(),
                format!("has no field in {}", self.message.descriptor().full_name()),
            ));
        }
        Ok(())
    }
}

pub fn read(desc: &MessageDescriptor, row: &Front) -> Reading {
    let mut reading = Reading {
        message: DynamicMessage::new(desc.clone()),
        unread: Vec::new(),
        refused: Vec::new(),
    };
    for key in row.keys() {
        let value = row.get(key).unwrap_or_default();
        // YAML's null: the row says the field is unset, not that it is "null".
        if matches!(value, "null" | "~") {
            continue;
        }
        let path: Vec<&str> = key.split('.').collect();
        match place(&mut reading.message, &path, value) {
            Ok(()) => {}
            Err(Miss::Unread) => reading.unread.push(key.to_string()),
            Err(Miss::Refused(why)) => reading.refused.push((key.to_string(), why)),
        }
    }
    reading
}

/// The hand reader's message over the descriptor's reading of the same row:
/// whatever the hand reader set stands, and whatever it left unset comes from
/// the row as the proto types it.
pub fn whole<T: Message + Default>(
    full_name: &str,
    hand: T,
    row: &Front,
) -> Result<(T, Reading), Fault> {
    let desc = message(full_name);
    let mut reading = read(&desc, row);
    let laid = DynamicMessage::decode(desc, hand.encode_to_vec().as_slice())
        .map_err(|why| Fault::Unreadable(why.to_string()))?;
    overlay(&mut reading.message, &laid);
    let merged = T::decode(reading.message.encode_to_vec().as_slice())
        .map_err(|why| Fault::Unreadable(why.to_string()))?;
    Ok((merged, reading))
}

/// [`whole`] for a table whose rows are one message each, refusing a row
/// that says anything its message cannot carry.
pub fn row<T: Message + Default>(
    full_name: &str,
    hand: T,
    name: &str,
    text: &str,
) -> Result<T, Fault> {
    let (merged, reading) = whole(full_name, hand, &Front::nested(text))?;
    reading.check(name)?;
    Ok(merged)
}

fn overlay(base: &mut DynamicMessage, over: &DynamicMessage) {
    for field in over.descriptor().fields() {
        if !over.has_field(&field) {
            continue;
        }
        let laid = over.get_field(&field);
        if !base.has_field(&field) {
            base.set_field(&field, laid.into_owned());
            continue;
        }
        let held = base.get_field_mut(&field);
        match (held, laid.as_ref()) {
            (Value::Message(held), Value::Message(laid)) => overlay(held, laid),
            // Element by element only while both readings agree on how many
            // there are; a hand reader that dropped or reordered entries
            // meant its list, not a blend.
            (Value::List(held), Value::List(laid)) if held.len() == laid.len() => {
                for (held, laid) in held.iter_mut().zip(laid) {
                    match (held, laid) {
                        (Value::Message(held), Value::Message(laid)) => overlay(held, laid),
                        (held, laid) => *held = laid.clone(),
                    }
                }
            }
            (Value::Map(held), Value::Map(laid)) => {
                for (key, laid) in laid {
                    match (held.get_mut(key), laid) {
                        (Some(Value::Message(held)), Value::Message(laid)) => overlay(held, laid),
                        _ => {
                            held.insert(key.clone(), laid.clone());
                        }
                    }
                }
            }
            (held, laid) => *held = laid.clone(),
        }
    }
}

fn place(msg: &mut DynamicMessage, path: &[&str], said: &str) -> Result<(), Miss> {
    let (name, rest) = path.split_first().ok_or(Miss::Unread)?;
    let desc = msg.descriptor();
    let field = desc
        .get_field_by_name(name)
        .or_else(|| desc.get_field_by_json_name(name))
        .ok_or(Miss::Unread)?;
    let kind = field.kind();

    if field.is_map() {
        let Kind::Message(entry) = kind else {
            return Err(Miss::Unread);
        };
        let (key, rest) = rest.split_first().ok_or(Miss::Unread)?;
        let key = map_key(&entry.map_entry_key_field().kind(), key)?;
        let value_kind = entry.map_entry_value_field().kind();
        let Value::Map(map) = msg.get_field_mut(&field) else {
            return Err(Miss::Unread);
        };
        if let Kind::Message(sub) = &value_kind
            && !special(sub)
        {
            let slot = map
                .entry(key)
                .or_insert_with(|| Value::Message(DynamicMessage::new(sub.clone())));
            let Value::Message(slot) = slot else {
                return Err(Miss::Unread);
            };
            return place(slot, rest, said);
        }
        map.insert(key, leaf(&value_kind, rest, said)?);
        return Ok(());
    }

    if field.is_list() && rest.is_empty() {
        let items = flow(said).ok_or(Miss::Refused(format!("'{said}' is not a list")))?;
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            values.push(leaf(&kind, &[], item)?);
        }
        msg.set_field(&field, Value::List(values));
        return Ok(());
    }

    if field.is_list() {
        let (at, rest) = rest.split_first().ok_or(Miss::Unread)?;
        let at: usize = at.parse().map_err(|_| Miss::Unread)?;
        let Value::List(list) = msg.get_field_mut(&field) else {
            return Err(Miss::Unread);
        };
        while list.len() <= at {
            list.push(Value::default_value(&kind));
        }
        if let Kind::Message(sub) = &kind
            && !special(sub)
        {
            let Value::Message(slot) = &mut list[at] else {
                return Err(Miss::Unread);
            };
            return place(slot, rest, said);
        }
        list[at] = leaf(&kind, rest, said)?;
        return Ok(());
    }

    if let Kind::Message(sub) = &kind
        && !special(sub)
    {
        if rest.is_empty() {
            return Err(Miss::Refused(format!(
                "is a {} block, not a value",
                sub.name()
            )));
        }
        let Value::Message(slot) = msg.get_field_mut(&field) else {
            return Err(Miss::Unread);
        };
        return place(slot, rest, said);
    }

    // A Struct gathers its keys from many paths, so it is filled in place
    // rather than replaced by each.
    if let Kind::Message(sub) = &kind
        && sub.full_name() == "google.protobuf.Struct"
    {
        let Value::Message(slot) = msg.get_field_mut(&field) else {
            return Err(Miss::Unread);
        };
        return structure(slot, rest, said);
    }
    let value = leaf(&kind, rest, said)?;
    msg.set_field(&field, value);
    Ok(())
}

/// A list written on its one line, `['a', 'b']`. Items are bare words in
/// every table that writes one, so a comma is always a separator.
fn flow(said: &str) -> Option<Vec<&str>> {
    let inner = said.strip_prefix('[')?.strip_suffix(']')?.trim();
    if inner.is_empty() {
        return Some(Vec::new());
    }
    Some(
        inner
            .split(',')
            .map(|item| item.trim().trim_matches(['\'', '"']))
            .collect(),
    )
}

/// The messages a row writes as one value rather than as a block.
fn special(desc: &MessageDescriptor) -> bool {
    matches!(
        desc.full_name(),
        "kbve.type.v1.Ulid" | "kbve.common.v1.Color" | "google.protobuf.Struct"
    )
}

fn leaf(kind: &Kind, rest: &[&str], said: &str) -> Result<Value, Miss> {
    if !rest.is_empty() {
        return Err(Miss::Unread);
    }
    let refuse = |what: &str| Miss::Refused(format!("'{said}' is not {what}"));
    Ok(match kind {
        Kind::String => Value::String(said.to_string()),
        Kind::Bool => match said {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => return Err(refuse("true or false")),
        },
        Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => {
            Value::I32(said.parse().map_err(|_| refuse("a whole number"))?)
        }
        Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => {
            Value::I64(said.parse().map_err(|_| refuse("a whole number"))?)
        }
        Kind::Uint32 | Kind::Fixed32 => {
            Value::U32(said.parse().map_err(|_| refuse("a whole number"))?)
        }
        Kind::Uint64 | Kind::Fixed64 => {
            Value::U64(said.parse().map_err(|_| refuse("a whole number"))?)
        }
        Kind::Float => Value::F32(said.parse().map_err(|_| refuse("a number"))?),
        Kind::Double => Value::F64(said.parse().map_err(|_| refuse("a number"))?),
        Kind::Enum(desc) => Value::EnumNumber(
            coded(desc, said).ok_or_else(|| refuse(&format!("a {}", desc.name())))?,
        ),
        Kind::Message(desc) if desc.full_name() == "kbve.type.v1.Ulid" => {
            let id = ulid::Ulid::from_string(said).map_err(|_| refuse("a ULID"))?;
            let mut msg = DynamicMessage::new(desc.clone());
            msg.set_field_by_name("value", Value::Bytes(Bytes::from(id.to_bytes().to_vec())));
            Value::Message(msg)
        }
        Kind::Message(desc) if desc.full_name() == "kbve.common.v1.Color" => {
            let colour = crate::mapdb::hex(said).ok_or_else(|| refuse("a #rrggbb colour"))?;
            let mut msg = DynamicMessage::new(desc.clone());
            msg.set_field_by_name("r", Value::F32(colour.r));
            msg.set_field_by_name("g", Value::F32(colour.g));
            msg.set_field_by_name("b", Value::F32(colour.b));
            Value::Message(msg)
        }
        Kind::Message(desc) => {
            return Err(Miss::Refused(format!(
                "is a {} block, not a value",
                desc.name()
            )));
        }
        Kind::Bytes => return Err(refuse("something a row can write as bytes")),
    })
}

/// An enum value by its full name, its name without the enum's prefix, or
/// its number.
fn coded(desc: &EnumDescriptor, said: &str) -> Option<i32> {
    if let Some(value) = desc.get_value_by_name(said) {
        return Some(value.number());
    }
    let spelled = said.replace(['-', ' '], "_").to_uppercase();
    let prefix = desc
        .get_value(0)
        .and_then(|zero| zero.name().strip_suffix("UNSPECIFIED").map(str::to_string))
        .unwrap_or_default();
    if let Some(value) = desc.get_value_by_name(&format!("{prefix}{spelled}")) {
        return Some(value.number());
    }
    let number: i32 = said.parse().ok()?;
    desc.get_value(number).map(|value| value.number())
}

fn map_key(kind: &Kind, said: &str) -> Result<MapKey, Miss> {
    let refuse = || Miss::Refused(format!("'{said}' is not a key of this map"));
    Ok(match kind {
        Kind::String => MapKey::String(said.to_string()),
        Kind::Bool => MapKey::Bool(said.parse().map_err(|_| refuse())?),
        Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => {
            MapKey::I32(said.parse().map_err(|_| refuse())?)
        }
        Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => {
            MapKey::I64(said.parse().map_err(|_| refuse())?)
        }
        Kind::Uint32 | Kind::Fixed32 => MapKey::U32(said.parse().map_err(|_| refuse())?),
        Kind::Uint64 | Kind::Fixed64 => MapKey::U64(said.parse().map_err(|_| refuse())?),
        _ => return Err(refuse()),
    })
}

/// A `google.protobuf.Struct` from the paths under it, typed the way the
/// item reader has always typed its free-form bonuses: a number if it reads
/// as one, then a flag, then a string.
fn structure(msg: &mut DynamicMessage, rest: &[&str], said: &str) -> Result<(), Miss> {
    if rest.is_empty() {
        return Err(Miss::Refused("is a block, not a value".into()));
    }
    let key = rest.join(".");
    let fields = msg
        .descriptor()
        .get_field_by_name("fields")
        .ok_or(Miss::Unread)?;
    let Kind::Message(entry) = fields.kind() else {
        return Err(Miss::Unread);
    };
    let Kind::Message(value_desc) = entry.map_entry_value_field().kind() else {
        return Err(Miss::Unread);
    };
    let mut value = DynamicMessage::new(value_desc);
    match (said.parse::<f64>(), said) {
        (Ok(n), _) => value.set_field_by_name("number_value", Value::F64(n)),
        (_, "true") => value.set_field_by_name("bool_value", Value::Bool(true)),
        (_, "false") => value.set_field_by_name("bool_value", Value::Bool(false)),
        _ => value.set_field_by_name("string_value", Value::String(said.to_string())),
    }
    let Value::Map(map) = msg.get_field_mut(&fields) else {
        return Err(Miss::Unread);
    };
    map.insert(MapKey::String(key), Value::Message(value));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn paths(msg: &DynamicMessage, at: &str, out: &mut BTreeSet<String>) {
        for (field, value) in msg.fields() {
            leaves(value, &format!("{at}{}", field.name()), out);
        }
    }

    fn leaves(value: &Value, here: &str, out: &mut BTreeSet<String>) {
        match value {
            Value::Message(m) => paths(m, &format!("{here}."), out),
            Value::List(l) => l
                .iter()
                .enumerate()
                .for_each(|(at, v)| leaves(v, &format!("{here}.{at}"), out)),
            Value::Map(m) => m
                .iter()
                .for_each(|(k, v)| leaves(v, &format!("{here}.{k:?}"), out)),
            _ => {
                out.insert(here.to_string());
            }
        }
    }

    fn root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// What a row says and its registry does not carry, by row.
    fn dropped(table: &str, full_name: &str, baked: &[(String, Vec<u8>)]) -> Vec<String> {
        let desc = message(full_name);
        let mut dropped = Vec::new();
        for (name, text) in crate::rows(&root().join(table)).unwrap() {
            let Some((_, bytes)) = baked.iter().find(|(r, _)| *r == name) else {
                continue;
            };
            let mut carried = BTreeSet::new();
            paths(
                &DynamicMessage::decode(desc.clone(), bytes.as_slice()).unwrap(),
                "",
                &mut carried,
            );
            let mut said = BTreeSet::new();
            paths(&read(&desc, &Front::nested(&text)).message, "", &mut said);
            dropped.extend(said.difference(&carried).map(|p| format!("{name}: {p}")));
        }
        dropped
    }

    #[test]
    fn every_item_row_reaches_its_registry_whole() {
        let baked: Vec<_> = crate::itemdb::read(&root().join("docs/itemdb"))
            .unwrap()
            .items
            .into_iter()
            .map(|i| (i.r#ref.clone(), i.encode_to_vec()))
            .collect();
        assert_eq!(
            dropped("docs/itemdb", "kbve.item.v1.Item", &baked),
            Vec::<String>::new()
        );
    }

    #[test]
    fn every_npc_row_reaches_its_registry_whole() {
        let baked: Vec<_> = crate::npcdb::read(&root().join("docs/npcdb"))
            .unwrap()
            .npcs
            .into_iter()
            .map(|n| (n.r#ref.clone(), n.encode_to_vec()))
            .collect();
        assert_eq!(
            dropped("docs/npcdb", "kbve.npc.v1.Npc", &baked),
            Vec::<String>::new()
        );
    }

    #[test]
    fn every_ground_row_reaches_its_registry_whole() {
        let baked: Vec<_> = crate::grounddb::read(&root().join("docs/grounddb"))
            .unwrap()
            .grounds
            .into_iter()
            .map(|g| (g.r#ref.clone(), g.encode_to_vec()))
            .collect();
        assert_eq!(
            dropped("docs/grounddb", "kbve.map.v1.Ground", &baked),
            Vec::<String>::new()
        );
    }

    #[test]
    fn every_habitat_row_reaches_its_registry_whole() {
        let baked: Vec<_> = crate::habitatdb::read(&root().join("docs/habitatdb"))
            .unwrap()
            .habitats
            .into_iter()
            .map(|h| (h.r#ref.clone(), h.encode_to_vec()))
            .collect();
        assert_eq!(
            dropped("docs/habitatdb", "kbve.map.v1.Habitat", &baked),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_colour_is_read_from_its_hex() {
        let row = Front::nested("---\nrock_line: '#ff8000'\n---\n");
        let reading = read(&message("kbve.map.v1.Ground"), &row);
        reading.check("thing").unwrap();
        let line = reading.message.get_field_by_name("rock_line").unwrap();
        let line = line.as_message().unwrap();
        let channel = |c: &str| line.get_field_by_name(c).unwrap().as_f32().unwrap();
        assert_eq!(
            [channel("r"), channel("g"), channel("b")],
            [1.0, 128.0 / 255.0, 0.0]
        );

        let row = Front::nested("---\nrock_line: 'brown'\n---\n");
        assert!(
            read(&message("kbve.map.v1.Ground"), &row)
                .check("thing")
                .is_err()
        );
    }

    #[test]
    fn a_short_enum_name_is_read_by_its_prefix() {
        let row = Front::nested("---\nrarity: 'rare'\npet:\n  growth_rate: 'medium-fast'\n---\n");
        let reading = read(&message("kbve.npc.v1.Npc"), &row);
        assert!(reading.refused.is_empty(), "{:?}", reading.refused);
        let growth = reading
            .message
            .get_field_by_name("pet")
            .unwrap()
            .as_message()
            .unwrap()
            .get_field_by_name("growth_rate")
            .unwrap()
            .as_enum_number();
        assert_eq!(growth, Some(3));
    }

    #[test]
    fn a_key_the_message_has_no_field_for_fails_the_row() {
        let row = Front::nested("---\npet:\n  captur_rate: 45\nsidebar:\n  hidden: true\n---\n");
        let reading = read(&message("kbve.npc.v1.Npc"), &row);
        let Err(Fault::Malformed(_, path, _)) = reading.check("thing") else {
            panic!("a misspelt key was read");
        };
        assert_eq!(path, "pet.captur_rate");
    }

    #[test]
    fn a_value_its_field_cannot_hold_fails_the_row() {
        let row = Front::nested("---\nlevel: 'high'\n---\n");
        let reading = read(&message("kbve.npc.v1.Npc"), &row);
        assert!(reading.check("thing").is_err());
    }

    #[test]
    fn a_list_on_one_line_is_its_items() {
        let row = Front::nested("---\ntags: ['a', 'b']\nabilities: []\n---\n");
        let reading = read(&message("kbve.npc.v1.Npc"), &row);
        reading.check("thing").unwrap();
        let tags = reading.message.get_field_by_name("tags").unwrap();
        assert_eq!(tags.as_list().unwrap().len(), 2);
    }
}
