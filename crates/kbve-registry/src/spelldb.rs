//! `docs/spelldb` as a `SpellRegistry`.
//!
//! One row per file, one message per row, in ref order. Ordered rather than
//! taken as the directory hands them over, because the output is committed:
//! a registry that reshuffles itself on a machine with a different readdir
//! is a diff nobody can read and a merge conflict nobody caused.
//!
//! # Loud about a row it cannot read
//!
//! Every field a spell actually needs is required here, and a row missing
//! one fails the whole generation rather than encoding a spell with an
//! empty name or a school of `UNSPECIFIED`. The alternative -- skip it and
//! carry on -- produces a registry that decodes cleanly and is quietly
//! missing a spell, which is the failure this whole pipeline exists to
//! stop.
//!
//! A row marked `drafted` is the exception. That is the tables' own way of
//! saying a row is not content yet, and the index file in each table uses
//! it; drafted rows are left out and nothing about them is checked.

use kbve_proto::kbve::common::v1::{Element, Rarity};
use kbve_proto::kbve::spell::v1::{Spell, SpellEffect, SpellRegistry, SpellTarget};
use kbve_proto::kbve::r#type::v1::Ulid;

use crate::front::Front;
use crate::{Fault, meta, reflect, rows, sole_keys};

/// A slug as the enum variant the schema codifies.
///
/// `holy` is `ELEMENT_HOLY`, `very_rare` is `RARITY_VERY_RARE`. A macro
/// rather than a generic function because the generated enums share no
/// trait carrying `from_str_name` -- it is an inherent method on each.
///
/// The prefix is written out rather than derived, because a wrong guess
/// would turn every value into `UNSPECIFIED`, which decodes cleanly and
/// does nothing.
macro_rules! coded {
    ($kind:ty, $prefix:literal, $row:expr, $field:expr, $slug:expr) => {{
        let slug: &str = $slug;
        let spelled = format!("{}_{}", $prefix, slug.replace('-', "_").to_uppercase());
        <$kind>::from_str_name(&spelled)
            .map(|found| found as i32)
            .ok_or_else(|| {
                Fault::Uncodified($row.to_string(), $field.to_string(), slug.to_string())
            })
    }};
}
pub(crate) use coded;

/// Reads every row in `docs/spelldb` into a registry.
pub fn read(table: &std::path::Path) -> Result<SpellRegistry, Fault> {
    let mut spells = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        spells.push(reflect::row("kbve.spell.v1.Spell", hand, &name, &text)?);
    }
    spells.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    sole_keys(spells.iter().map(|s| (s.r#ref.as_str(), s.key)))?;
    Ok(SpellRegistry {
        meta: Some(meta("docs/spelldb")),
        spells,
    })
}

/// One row as a spell.
///
/// Public so that the fault cases can be shown a row rather than a
/// directory: what this rejects is the interesting half.
pub fn read_row(name: &str, row: &Front) -> Result<Spell, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    Ok(Spell {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        key: row
            .int("key")
            .ok_or_else(|| Fault::Missing(name.to_string(), "key".into()))? as u32,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        school: coded!(Element, "ELEMENT", name, "school", &want("school")?)?,
        target: coded!(
            SpellTarget,
            "SPELL_TARGET",
            name,
            "target",
            &want("target")?
        )?,
        effect: coded!(
            SpellEffect,
            "SPELL_EFFECT",
            name,
            "effect",
            &want("effect")?
        )?,
        rarity: coded!(Rarity, "RARITY", name, "rarity", &want("rarity")?)?,
        emoji: row.get("emoji").map(str::to_string),
        img: row.get("img").map(str::to_string),
        mana_cost: row.int("mana_cost").map(|n| n as u32),
        cooldown_ms: row.int("cooldown_ms").map(|n| n as u32),
        cast_time_ms: row.int("cast_time_ms").map(|n| n as u32),
        range: row.int("range").map(|n| n as u32),
        radius: row.int("radius").map(|n| n as u32),
        power: row.int("power").map(|n| n as i32),
        duration_ms: row.int("duration_ms").map(|n| n as u32),
        level_req: row.int("level_req").map(|n| n as u32),
        status_ref: row.get("status_ref").map(str::to_string),
        drafted: row.flag("drafted"),
        mend: row.int("mend").map(|n| n as u32),
        ..Spell::default()
    })
}

/// A ULID in its textual form as the sixteen bytes the wire carries.
pub(crate) fn ulid(row: &str, text: &str) -> Result<Ulid, Fault> {
    ulid::Ulid::from_string(text)
        .map(|id| Ulid {
            value: id.to_bytes().to_vec(),
        })
        .map_err(|_| Fault::NotAUlid(row.to_string(), text.to_string()))
}
