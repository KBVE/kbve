//! `docs/ruledb` as a `RuleRegistry`: a rule of the world that moves a number
//! one way or the other, such as a blow struck from higher ground.
//!
//! One row per file, in ref order, read as `statusdb` reads its rows.

use kbve_proto::kbve::rule::v1::{RuleRegistry, WorldRule};

use crate::front::Front;
use crate::spelldb::ulid;
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/ruledb` into a registry.
pub fn read(table: &std::path::Path) -> Result<RuleRegistry, Fault> {
    let mut rules = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        rules.push(reflect::row("kbve.rule.v1.WorldRule", hand, &name, &text)?);
    }
    rules.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(RuleRegistry {
        meta: Some(meta("docs/ruledb")),
        rules,
    })
}

/// One row as a rule.
pub fn read_row(name: &str, row: &Front) -> Result<WorldRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let share = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match said.is_finite() && said >= 0.0 {
            true => Ok(said as f32),
            false => Err(Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("{said} is not a share"),
            )),
        }
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let more = share("more")?;
    let less = share("less")?;
    // A rule that helps less going for a body than against it is two rules
    // with their names swapped.
    if more < less {
        return Err(Fault::Malformed(
            name.to_string(),
            "more".into(),
            format!("{more} is under less, {less}"),
        ));
    }

    Ok(WorldRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        more,
        less,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn higher(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: higher-ground\nid: '01M7NZQGEQT9B2QQ0WJMNWKPSD'\n\
             name: Higher Ground\n{rest}---\n"
        ))
    }

    #[test]
    fn a_row_reads_its_shares() {
        let rule = read_row("higher-ground", &higher("more: 1.25\nless: 0.8\n")).unwrap();
        assert_eq!((rule.more, rule.less), (1.25, 0.8));
    }

    #[test]
    fn a_share_under_its_other_side_is_refused() {
        assert!(matches!(
            read_row("higher-ground", &higher("more: 0.8\nless: 1.25\n")),
            Err(Fault::Malformed(_, field, _)) if field == "more"
        ));
    }

    #[test]
    fn a_negative_share_is_refused() {
        assert!(matches!(
            read_row("higher-ground", &higher("more: 1.25\nless: -1\n")),
            Err(Fault::Malformed(_, field, _)) if field == "less"
        ));
    }
}
