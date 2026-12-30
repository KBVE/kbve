//! `docs/professiondb` as a `ProfessionRegistry`.
//!
//! A directory per profession rather than a file: `index.mdx` is the
//! profession and every other row in the directory is one of its actions.
//! The rows at the top of the table are the table's own index and are not
//! content.
//!
//! Ordered by ref at both levels, for `spelldb`'s reason -- the output is
//! committed, and a registry that reshuffles itself is a diff nobody wrote.
//!
//! An action is read in full, chances and all. The one consumer before this
//! read JSON with the chance thrown away, so a 4% emerald from a copper vein
//! came out of every swing.

use std::path::Path;

use kbve_proto::kbve::common::v1::ItemAmount;
use kbve_proto::kbve::profession::v1::{
    CurveKind, ExperienceCurve, Profession, ProfessionAction, ProfessionCategory,
    ProfessionRegistry, ProfessionUnlock,
};
use kbve_proto::kbve::vehicle::v1::ModuleKind;
use prost::Message;

use crate::front::Front;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, reflect, rows, sole_keys};

/// The games a row's tags may keep it to.
pub const GAMES: [&str; 3] = ["rareicon", "rentearth", "chuckrpg"];

/// Whether `game` plays a profession or an action with these tags: one tagged
/// with games is played only in those.
pub fn played_in(tags: &[String], game: &str) -> bool {
    let mut games = tags.iter().filter(|tag| GAMES.contains(&tag.as_str()));
    let Some(first) = games.next() else {
        return true;
    };
    first == game || games.any(|tag| tag == game)
}

/// Reads every profession in `docs/professiondb` into a registry.
pub fn read(table: &Path) -> Result<ProfessionRegistry, Fault> {
    if !table.is_dir() {
        return Err(Fault::NoTable(table.display().to_string()));
    }
    let listing = std::fs::read_dir(table).map_err(|why| Fault::Unreadable(why.to_string()))?;
    let mut dirs = Vec::new();
    for entry in listing {
        let path = entry
            .map_err(|why| Fault::Unreadable(why.to_string()))?
            .path();
        if path.is_dir() {
            dirs.push(path);
        }
    }
    dirs.sort();

    let mut professions = Vec::new();
    for dir in dirs {
        if let Some(profession) = read_profession(&dir)? {
            professions.push(profession);
        }
    }
    sole_keys(professions.iter().map(|p| (p.r#ref.as_str(), p.key)))?;
    // An action's key is looked up without its profession, so it is one
    // number space across all of them.
    let actions = professions.iter().flat_map(|p| &p.actions);
    sole_keys(actions.map(|a| (a.r#ref.as_str(), a.key)))?;
    Ok(ProfessionRegistry {
        meta: Some(meta("docs/professiondb")),
        professions,
    })
}

/// One profession's directory, or `None` where its index is drafted.
fn read_profession(dir: &Path) -> Result<Option<Profession>, Fault> {
    let named = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_string();
    let mut index = None;
    let mut actions = Vec::new();
    for (name, text) in rows(dir)? {
        let row = Front::parse(&text);
        if name == "index" {
            index = Some((row, text));
            continue;
        }
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let said = row
            .get("profession")
            .ok_or_else(|| Fault::Missing(name.clone(), "profession".into()))?;
        // Filed under one profession and naming another is a row that would
        // be levelled by the wrong skill.
        if said != named {
            return Err(Fault::Misfiled(format!("{named}/{name}"), said.to_string()));
        }
        let action = read_action(&name, &row)?;
        actions.push(whole(
            "kbve.profession.v1.ProfessionAction",
            action,
            &name,
            &text,
        )?);
    }
    let Some((index, text)) = index else {
        return Err(Fault::Missing(named, "index.mdx".into()));
    };
    if index.flag("drafted") == Some(true) {
        return Ok(None);
    }
    actions.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    let profession = read_index(&named, &index, actions)?;
    whole("kbve.profession.v1.Profession", profession, &named, &text).map(Some)
}

/// The site's keys: which of its two schemas a row is, and the profession an
/// action is filed under, which is checked against its directory.
const SITE_KEYS: &[&str] = &["kind", "profession"];

/// The hand reader's message laid over the row as the descriptor reads it,
/// refusing a key with no field.
fn whole<T: Message + Default>(
    full_name: &str,
    hand: T,
    name: &str,
    text: &str,
) -> Result<T, Fault> {
    let (merged, mut reading) = reflect::whole(full_name, hand, &Front::nested(text))?;
    reading
        .unread
        .retain(|path| !SITE_KEYS.contains(&path.as_str()));
    reading.check(name)?;
    Ok(merged)
}

/// A profession's own row, given the actions already read beside it.
pub fn read_index(
    name: &str,
    row: &Front,
    actions: Vec<ProfessionAction>,
) -> Result<Profession, Fault> {
    let want = wanting(name, row);
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let number = |key: &str| -> Result<u32, Fault> {
        row.int(key)
            .map(|n| n as u32)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };

    let experience_curve = match row.get("experience_curve.kind") {
        None => None,
        Some(kind) => Some(ExperienceCurve {
            kind: coded!(CurveKind, "CURVE_KIND", name, "experience_curve.kind", kind)?,
            base_xp: number("experience_curve.base_xp")?,
            growth_factor: row
                .float("experience_curve.growth_factor")
                .map(|n| n as f32),
            max_level: number("experience_curve.max_level")?,
            level_table: list(row, "experience_curve.level_table")
                .iter()
                .filter_map(|n| n.parse().ok())
                .collect(),
        }),
    };

    let unlocks = (0..)
        .map_while(|at| {
            let level = row.int(&format!("unlocks.{at}.level"))?;
            let field = |key: &str| row.get(&format!("unlocks.{at}.{key}")).map(str::to_string);
            Some(ProfessionUnlock {
                level: level as u32,
                action_ref: field("action_ref"),
                reward_ref: field("reward_ref"),
                description: field("description"),
            })
        })
        .collect();

    Ok(Profession {
        r#ref: slug,
        key: number("key")?,
        id: Some(ulid(name, &want("id")?)?),
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        lore: row.get("lore").map(str::to_string),
        category: coded!(
            ProfessionCategory,
            "PROFESSION_CATEGORY",
            name,
            "category",
            &want("category")?
        )?,
        tags: list(row, "tags"),
        emoji: row.get("emoji").map(str::to_string),
        icon: row.get("icon").map(str::to_string),
        img: row.get("img").map(str::to_string),
        max_level: number("max_level")?,
        experience_curve,
        actions,
        unlocks,
        extensions: Vec::new(),
        credits: row.get("credits").map(str::to_string),
        drafted: row.flag("drafted"),
        trade_level: row.int("trade_level").map(|n| n as u32),
        harm_per_level: row.float("harm_per_level").map(|n| n as f32),
    })
}

/// One action row.
pub fn read_action(name: &str, row: &Front) -> Result<ProfessionAction, Fault> {
    let want = wanting(name, row);
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let number = |key: &str| -> Result<u32, Fault> {
        row.int(key)
            .map(|n| n as u32)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };

    Ok(ProfessionAction {
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        inputs: amounts(name, row, "inputs")?,
        outputs: amounts(name, row, "outputs")?,
        required_level: number("required_level")?,
        xp_reward: number("xp_reward")?,
        duration_ms: row.int("duration_ms").map(|n| n as u32),
        tool_refs: list(row, "tool_refs"),
        emoji: row.get("emoji").map(str::to_string),
        icon: row.get("icon").map(str::to_string),
        key: number("key")?,
        facility_refs: list(row, "facility_refs"),
        resource_node_ref: row.get("resource_node_ref").map(str::to_string),
        outgrown_level: row.int("outgrown_level").map(|n| n as u32),
        haste_per_level: row.float("haste_per_level").map(|n| n as f32),
        spare_per_level: row.float("spare_per_level").map(|n| n as f32),
        care_per_level: row.float("care_per_level").map(|n| n as f32),
        mends: mends(name, row)?,
        tags: list(row, "tags"),
        regrow_seconds: row.int("regrow_seconds").map(|n| n as u32),
    })
}

/// The ship parts an action mends, by kind name.
fn mends(name: &str, row: &Front) -> Result<Vec<i32>, Fault> {
    list(row, "mends")
        .iter()
        .map(|kind| {
            ModuleKind::from_str_name(&format!("MODULE_KIND_{}", kind.to_uppercase()))
                .filter(|&k| k != ModuleKind::Unspecified)
                .map(|k| k as i32)
                .ok_or_else(|| {
                    Fault::Malformed(
                        name.into(),
                        "mends".into(),
                        format!("{kind} is no module kind"),
                    )
                })
        })
        .collect()
}

fn wanting<'a>(name: &'a str, row: &'a Front) -> impl Fn(&str) -> Result<String, Fault> + 'a {
    move |key| {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    }
}

/// A list of item amounts, numbered from nought until one is missing.
fn amounts(name: &str, row: &Front, field: &str) -> Result<Vec<ItemAmount>, Fault> {
    let mut out = Vec::new();
    for at in 0.. {
        let key = |part: &str| format!("{field}.{at}.{part}");
        let Some(item_ref) = row.get(&key("item_ref")) else {
            break;
        };
        out.push(ItemAmount {
            item_ref: item_ref.to_string(),
            item_name: row.get(&key("item_name")).map(str::to_string),
            quantity: row
                .int(&key("quantity"))
                .ok_or_else(|| Fault::Missing(name.to_string(), key("quantity")))?
                as u32,
            chance: row.float(&key("chance")).map(|n| n as f32),
            consumed: row.flag(&key("consumed")),
        });
    }
    Ok(out)
}

/// A list of scalars, written either way the tables write one: `['pickaxe']`
/// on the line, or one `- pickaxe` per line below it.
///
/// The frontmatter reader does not read the first form and hands it over as
/// the text it was, so it is taken apart here.
pub(crate) fn list(row: &Front, field: &str) -> Vec<String> {
    if let Some(inline) = row
        .get(field)
        .and_then(|said| said.strip_prefix('['))
        .and_then(|said| said.strip_suffix(']'))
    {
        return inline
            .split(',')
            .map(|item| item.trim().trim_matches(['\'', '"']).to_string())
            .filter(|item| !item.is_empty())
            .collect();
    }
    (0..)
        .map_while(|at| row.get(&format!("{field}.{at}")).map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIG: &str = "---\ntitle: 'Dig'\nkind: 'action'\nprofession: 'mining'\nref: 'dig'\n\
                       key: 1\nname: 'Dig'\nrequired_level: 1\nxp_reward: 2\n";

    fn action(rest: &str) -> Result<ProfessionAction, Fault> {
        let text = format!("{DIG}{rest}---\n");
        let hand = read_action("dig", &Front::parse(&text))?;
        whole("kbve.profession.v1.ProfessionAction", hand, "dig", &text)
    }

    #[test]
    fn a_tag_that_names_a_game_keeps_a_row_to_it() {
        let played = |tags: &[&str]| {
            let tags: Vec<String> = tags.iter().map(ToString::to_string).collect();
            GAMES.map(|game| played_in(&tags, game))
        };
        assert_eq!(played(&[]), [true; 3]);
        assert_eq!(played(&["wood"]), [true; 3]);
        assert_eq!(played(&["wood", "chuckrpg"]), [false, false, true]);
        assert_eq!(played(&["rentearth", "chuckrpg"]), [false, true, true]);
    }

    /// A game takes the first row of a node by its ref alone, tags unread.
    #[test]
    fn no_action_kept_to_a_game_names_a_node() {
        let registry = ProfessionRegistry::decode(crate::PROFESSIONDB).unwrap();
        for action in registry.professions.iter().flat_map(|p| &p.actions) {
            let kept = GAMES.iter().any(|game| !played_in(&action.tags, game));
            assert!(
                !kept || action.resource_node_ref.is_none(),
                "{}",
                action.r#ref
            );
        }
    }

    #[test]
    fn the_site_keys_are_not_a_field() {
        assert_eq!(action("").unwrap().xp_reward, 2);
    }

    #[test]
    fn a_key_the_action_has_no_field_for_fails_the_row() {
        assert!(matches!(
            action("xp_rewards: 3\n"),
            Err(Fault::Malformed(_, path, _)) if path == "xp_rewards"
        ));
    }

    #[test]
    fn a_key_the_profession_has_no_field_for_fails_the_row() {
        let text = "---\nkind: 'profession'\nref: 'mining'\nkey: 1\n\
                    id: '01M0EMJVE6XBRG6J1FX8742R5P'\nname: 'Mining'\n\
                    category: 'gathering'\nmax_level: 99\nmax_levle: 98\n---\n";
        let hand = read_index("mining", &Front::parse(text), Vec::new()).unwrap();
        assert!(matches!(
            whole("kbve.profession.v1.Profession", hand, "mining", text),
            Err(Fault::Malformed(_, path, _)) if path == "max_levle"
        ));
    }
}
