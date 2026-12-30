//! `docs/bonedb` as a `BoneRegistry`: each rig a game drives, and the facts
//! about its bones that the game and its garment tooling have to agree on.
//!
//! The first table read by its descriptor alone. Past the row's identity,
//! nothing here names a field, so a field added to `kbve.bones.v1.Rig` is
//! read from the rows the moment the schema has it.

use std::collections::BTreeSet;

use kbve_proto::kbve::bones::v1::{BoneRegistry, Rig};

use crate::front::Front;
use crate::spelldb::ulid;
use crate::{Fault, meta, reflect, rows};

pub fn read(table: &std::path::Path) -> Result<BoneRegistry, Fault> {
    let mut rigs = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::nested(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let want = |key: &str| -> Result<String, Fault> {
            row.get(key)
                .filter(|said| !said.is_empty())
                .map(str::to_string)
                .ok_or_else(|| Fault::Missing(name.clone(), key.to_string()))
        };
        let slug = want("ref")?;
        if slug != name {
            return Err(Fault::Misfiled(name, slug));
        }
        let hand = Rig {
            id: Some(ulid(&name, &want("id")?)?),
            r#ref: slug,
            name: want("name")?,
            skeleton: want("skeleton")?,
            ..Default::default()
        };
        let (rig, reading) = reflect::whole("kbve.bones.v1.Rig", hand, &row)?;
        reading.check(&name)?;
        rigs.push(rig);
    }
    rigs.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(BoneRegistry {
        meta: Some(meta("docs/bonedb")),
        rigs,
    })
}

/// Refuses a rig that names a bone twice, or, once its skeleton is written
/// down, one that names a bone or parent the skeleton does not have: a
/// misspelt bone is a weight no tool moves.
pub fn check(registry: &BoneRegistry) -> Result<(), Fault> {
    for rig in &registry.rigs {
        let wrong =
            |field: &str, why: String| Fault::Malformed(rig.r#ref.clone(), field.into(), why);
        let mut seen = BTreeSet::new();
        for bone in &rig.unposed {
            if !seen.insert(bone.as_str()) {
                return Err(wrong("unposed", format!("names {bone} twice")));
            }
        }
        if rig.bones.is_empty() {
            continue;
        }
        let named: BTreeSet<&str> = rig.bones.iter().map(|b| b.name.as_str()).collect();
        if named.len() != rig.bones.len() {
            return Err(wrong("bones", "names a bone twice".into()));
        }
        if let Some(stray) = rig.unposed.iter().find(|b| !named.contains(b.as_str())) {
            return Err(wrong(
                "unposed",
                format!("names {stray}, which the skeleton has not"),
            ));
        }
        let orphan = rig
            .bones
            .iter()
            .filter_map(|b| b.parent.as_deref())
            .find(|p| !named.contains(p));
        if let Some(orphan) = orphan {
            return Err(wrong(
                "bones",
                format!("parents a bone to {orphan}, which the skeleton has not"),
            ));
        }
    }
    Ok(())
}
