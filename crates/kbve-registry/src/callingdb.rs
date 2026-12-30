//! `docs/callingdb` as a `CallingRegistry`: what a body is raised to do --
//! scout, soldier, mage -- apart from the kin it is born as.
//!
//! One row per file, in ref order, read as `spelldb` reads its rows and loud
//! about a row it cannot read for the same reason. [`check`] holds every name
//! a calling or a creature row spells against the table it names.

use kbve_proto::kbve::calling::v1::{
    Calling, CallingKit, CallingRegistry, CallingResource, CallingStyle,
};
use kbve_proto::kbve::common::v1::EquipSlot;
use kbve_proto::kbve::map::v1::MapRegistry;
use kbve_proto::kbve::npc::v1::NpcRegistry;
use kbve_proto::kbve::spell::v1::SpellRegistry;

use crate::front::Front;
use crate::professiondb::list;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/callingdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<CallingRegistry, Fault> {
    let mut callings = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        callings.push(reflect::row("kbve.calling.v1.Calling", hand, &name, &text)?);
    }
    callings.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(CallingRegistry {
        meta: Some(meta("docs/callingdb")),
        callings,
    })
}

/// One row as a calling.
pub fn read_row(name: &str, row: &Front) -> Result<Calling, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    Ok(Calling {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        style: coded!(
            CallingStyle,
            "CALLING_STYLE",
            name,
            "style",
            &want("style")?
        )?,
        // Absent for a calling that spends neither, an engineer's.
        resource: match row.get("resource") {
            Some(said) => coded!(CallingResource, "CALLING_RESOURCE", name, "resource", said)?,
            None => CallingResource::Unspecified as i32,
        },
        trains_at: list(row, "trains_at"),
        kit: kit(name, row)?,
        spells: list(row, "spells"),
        drafted: row.flag("drafted"),
    })
}

fn kit(name: &str, row: &Front) -> Result<Vec<CallingKit>, Fault> {
    let mut kit = Vec::new();
    for at in 0.. {
        let key = |field: &str| format!("kit.{at}.{field}");
        let Some(slot) = row.get(&key("slot")) else {
            break;
        };
        let wants = list(row, &key("wants"));
        if wants.is_empty() {
            return Err(Fault::Missing(name.to_string(), key("wants")));
        }
        kit.push(CallingKit {
            slot: coded!(EquipSlot, "EQUIP_SLOT", name, key("slot"), slot)?,
            wants,
        });
    }
    Ok(kit)
}

/// Every name a calling or a creature row spells, held to the row it names: a
/// creature's calling, and a calling's buildings and spells. A typo here would
/// otherwise be a scout nobody can train, or a mage taught nothing.
pub fn check(
    callings: &CallingRegistry,
    npcs: &NpcRegistry,
    spells: &SpellRegistry,
    map: &MapRegistry,
) -> Result<(), Fault> {
    let unnamed = |row: &str, field: &str, said: &str, table: &str| {
        Fault::Malformed(
            row.to_string(),
            field.to_string(),
            format!("names {said}, which no {table} row is"),
        )
    };
    for npc in &npcs.npcs {
        if let Some(calling) = &npc.calling
            && !callings.callings.iter().any(|row| &row.r#ref == calling)
        {
            return Err(unnamed(&npc.r#ref, "calling", calling, "docs/callingdb"));
        }
    }
    for calling in &callings.callings {
        if let Some(hall) = calling
            .trains_at
            .iter()
            .find(|hall| !map.object_defs.iter().any(|def| &def.r#ref == *hall))
        {
            return Err(unnamed(&calling.r#ref, "trains_at", hall, "docs/mapdb"));
        }
        if let Some(spell) = calling
            .spells
            .iter()
            .find(|spell| !spells.spells.iter().any(|row| &row.r#ref == *spell))
        {
            return Err(unnamed(&calling.r#ref, "spells", spell, "docs/spelldb"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scout() -> Front {
        Front::parse(
            "---\nref: scout\nid: '01M4QBG15K91Q4GB3WVSDQX2Q1'\nname: Scout\n\
             style: melee\nresource: rage\ntrains_at: [barracks]\n\
             kit:\n  - slot: feet\n    wants: [leather, light]\n---\n",
        )
    }

    #[test]
    fn a_row_reads_its_style_halls_and_kit() {
        let calling = read_row("scout", &scout()).unwrap();
        assert_eq!(calling.style, CallingStyle::Melee as i32);
        assert_eq!(calling.resource, CallingResource::Rage as i32);
        assert_eq!(calling.trains_at, ["barracks"]);
        assert_eq!(calling.kit.len(), 1);
        assert_eq!(calling.kit[0].slot, EquipSlot::Feet as i32);
        assert_eq!(calling.kit[0].wants, ["leather", "light"]);
    }

    #[test]
    fn a_slot_that_wants_nothing_is_refused() {
        let row = Front::parse(
            "---\nref: scout\nid: '01M4QBG15K91Q4GB3WVSDQX2Q1'\nname: Scout\n\
             style: melee\nresource: rage\nkit:\n  - slot: feet\n---\n",
        );
        assert_eq!(
            read_row("scout", &row),
            Err(Fault::Missing("scout".into(), "kit.0.wants".into()))
        );
    }

    #[test]
    fn a_hall_or_a_calling_nobody_wrote_is_refused() {
        let callings = CallingRegistry {
            callings: vec![read_row("scout", &scout()).unwrap()],
            ..Default::default()
        };
        let none = (
            NpcRegistry::default(),
            SpellRegistry::default(),
            MapRegistry::default(),
        );
        assert!(
            check(&callings, &none.0, &none.1, &none.2).is_err(),
            "barracks is in no map"
        );
        let npcs = NpcRegistry {
            npcs: vec![kbve_proto::kbve::npc::v1::Npc {
                r#ref: "goblin-scout".into(),
                calling: Some("sout".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(check(&CallingRegistry::default(), &npcs, &none.1, &none.2).is_err());
    }
}
