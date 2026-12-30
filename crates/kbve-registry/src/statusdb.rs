//! `docs/statusdb` as a `StatusRegistry`: the rule each condition a body
//! carries runs by -- how often it ticks, how long, how a second dose meets
//! the first, and what a tick takes.
//!
//! One row per file, in ref order, read as `spelldb` reads its rows and loud
//! about a row it cannot read for the same reason: a condition with no tick
//! is one the runtime would divide by.

use kbve_proto::kbve::item::v1::StatusEffectKind;
use kbve_proto::kbve::status::v1::{StatusRegistry, StatusRule, StatusStacking};

use crate::front::Front;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/statusdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<StatusRegistry, Fault> {
    let mut statuses = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        statuses.push(reflect::row(
            "kbve.status.v1.StatusRule",
            hand,
            &name,
            &text,
        )?);
    }
    statuses.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(StatusRegistry {
        meta: Some(meta("docs/statusdb")),
        statuses,
    })
}

/// One row as a status rule.
pub fn read_row(name: &str, row: &Front) -> Result<StatusRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let count = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("{said} is not a count"),
            )
        })
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }

    let every_world_minutes = count("every_world_minutes")?;
    let ticks = count("ticks")?;
    for (key, said) in [
        ("every_world_minutes", every_world_minutes),
        ("ticks", ticks),
    ] {
        if said == 0 {
            return Err(Fault::Malformed(
                name.to_string(),
                key.to_string(),
                "a course of nothing never ticks".into(),
            ));
        }
    }
    let stacking = coded!(
        StatusStacking,
        "STATUS_STACKING",
        name,
        "stacking",
        &want("stacking")?
    )?;
    // Levels that add need somewhere to stop, or a crowd of cuts is no limit.
    let deepest = match StatusStacking::try_from(stacking) {
        Ok(StatusStacking::Deepen) => Some(count("deepest")?),
        _ => row.int("deepest").map(|_| count("deepest")).transpose()?,
    };

    Ok(StatusRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        kind: coded!(
            StatusEffectKind,
            "STATUS_EFFECT_KIND",
            name,
            "kind",
            &want("kind")?
        )?,
        every_world_minutes,
        ticks,
        stacking,
        deepest,
        hurt_tenths_per_level: count("hurt_tenths_per_level")?,
    })
}

/// The runtime finds a rule by its kind, so two rows of one kind would leave
/// one of them never read.
pub fn check(statuses: &StatusRegistry) -> Result<(), Fault> {
    for (at, status) in statuses.statuses.iter().enumerate() {
        if let Some(first) = statuses.statuses[..at]
            .iter()
            .find(|earlier| earlier.kind == status.kind)
        {
            return Err(Fault::Malformed(
                status.r#ref.clone(),
                "kind".into(),
                format!("is {}'s already", first.r#ref),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bleed(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: bleed\nid: '01M4SR1YY244AV675KT177JAFX'\nname: Bleed\n\
             kind: bleed\nevery_world_minutes: 2\nticks: 5\n\
             hurt_tenths_per_level: 5\n{rest}---\n"
        ))
    }

    #[test]
    fn a_row_reads_its_kind_tick_and_stacking() {
        let rule = read_row("bleed", &bleed("stacking: deepen\ndeepest: 6\n")).unwrap();
        assert_eq!(rule.kind, StatusEffectKind::Bleed as i32);
        assert_eq!(rule.stacking, StatusStacking::Deepen as i32);
        assert_eq!(
            (rule.every_world_minutes, rule.ticks, rule.deepest),
            (2, 5, Some(6))
        );
        assert_eq!(rule.hurt_tenths_per_level, 5);
    }

    #[test]
    fn levels_that_add_with_nowhere_to_stop_are_refused() {
        assert_eq!(
            read_row("bleed", &bleed("stacking: deepen\n")),
            Err(Fault::Missing("bleed".into(), "deepest".into()))
        );
    }

    #[test]
    fn a_tick_of_no_minutes_is_refused() {
        let row = Front::parse(
            "---\nref: bleed\nid: '01M4SR1YY244AV675KT177JAFX'\nname: Bleed\n\
             kind: bleed\nevery_world_minutes: 0\nticks: 5\nstacking: worst\n\
             hurt_tenths_per_level: 5\n---\n",
        );
        assert!(matches!(
            read_row("bleed", &row),
            Err(Fault::Malformed(_, field, _)) if field == "every_world_minutes"
        ));
    }

    #[test]
    fn two_rows_of_one_kind_are_refused() {
        let rule = read_row("bleed", &bleed("stacking: worst\n")).unwrap();
        let statuses = StatusRegistry {
            statuses: vec![rule.clone(), rule],
            ..Default::default()
        };
        assert!(check(&statuses).is_err());
    }
}
