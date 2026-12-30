//! `docs/questdb` as a `QuestRegistry`, every row read by the descriptor.
//!
//! The hand reader holds only identity -- the ULID, and the ref against the
//! file it is filed under -- and the descriptor reads the rest, so a field the
//! proto grows reaches the registry with no reader to update.

use kbve_proto::kbve::quest::v1::{Quest, QuestRegistry};

use crate::front::Front;
use crate::spelldb::ulid;
use crate::{Fault, meta, reflect, rows};

/// Reads every row in `docs/questdb` into a registry.
pub fn read(table: &std::path::Path) -> Result<QuestRegistry, Fault> {
    let mut quests = Vec::new();
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        let hand = read_row(&name, &row)?;
        let quest: Quest = reflect::row("kbve.quest.v1.Quest", hand, &name, &text)?;
        offered(&quest, &table.join("../../apps"))?;
        quests.push(quest);
    }
    quests.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(QuestRegistry {
        meta: Some(meta("docs/questdb")),
        quests,
        ..Default::default()
    })
}

/// Refuses a quest no game offers, or one naming a game with no project
/// under `apps`.
fn offered(quest: &Quest, apps: &std::path::Path) -> Result<(), Fault> {
    let wrong = |why: String| Fault::Malformed(quest.r#ref.clone(), "games".into(), why);
    if quest.games.is_empty() {
        return Err(wrong("offered by no game".into()));
    }
    match quest.games.iter().find(|game| !apps.join(game).is_dir()) {
        Some(game) => Err(wrong(format!("no apps/{game} project"))),
        None => Ok(()),
    }
}

/// One row's identity as a quest.
pub fn read_row(name: &str, row: &Front) -> Result<Quest, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    Ok(Quest {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        title: want("title")?,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quest_is_offered_by_games_there_are() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let quest = |games: &[&str]| Quest {
            r#ref: "q".into(),
            games: games.iter().map(|g| g.to_string()).collect(),
            ..Default::default()
        };
        assert!(offered(&quest(&["rentearth", "discordsh"]), &apps).is_ok());
        assert!(offered(&quest(&[]), &apps).is_err());
        assert!(offered(&quest(&["no-such-game"]), &apps).is_err());
    }
}
