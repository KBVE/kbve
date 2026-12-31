//! What the player has learned: every profession by its category, its level,
//! and how far into the next one they are. Levels are counted by
//! `bevy_skills::level_in`, the rule the server holds a vein's gate to.

use bevy::prelude::*;
use bevy_skills::XpCurve;
use kbve_i18n::I18n;

use super::widget::{column, fixed_label, label, row};
use super::{Body, Panel, theme};
use crate::GameSet;
use crate::i18n::keys::skills;
use crate::scenery::spoils::{Experience, professions};

const NAME_WIDTH: f32 = 96.0;
const BAR_WIDTH: f32 = 120.0;
const BAR_HEIGHT: f32 = 6.0;

pub struct SkillsPanelPlugin;

impl Plugin for SkillsPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(GameSet::Present));
    }
}

/// Categories in the order the panel lists them, with their headings.
const CATEGORIES: [(&str, &str); 4] = [
    ("combat", skills::COMBAT),
    ("gathering", skills::GATHERING),
    ("production", skills::PRODUCTION),
    ("support", skills::SUPPORT),
];

/// A profession as the panel shows it.
#[derive(Debug, PartialEq)]
struct Standing {
    category: &'static str,
    name: &'static str,
    level: u32,
    xp: u64,
    /// Through the current level, nought to one.
    through: f32,
}

fn standings(experience: &Experience) -> Vec<Standing> {
    professions()
        .professions()
        .iter()
        .filter(|profession| rareicon_world::craft::plied(&profession.r#ref))
        .map(|profession| {
            let xp = experience.0.get(&profession.r#ref).copied().unwrap_or(0);
            let curve = profession
                .curve
                .as_ref()
                .and_then(XpCurve::of)
                .unwrap_or_default();
            Standing {
                category: profession.category.as_str(),
                name: profession.name.as_str(),
                level: experience.level(&profession.r#ref),
                xp,
                through: curve.progress(xp),
            }
        })
        .collect()
}

fn fill(
    mut commands: Commands,
    experience: Res<Experience>,
    open: Res<super::Open>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    // A shut panel is not rebuilt as experience comes in; it catches up when
    // opened.
    mut stale: Local<bool>,
    mut was_open: Local<bool>,
    i18n: Res<I18n>,
) {
    let opening = open.is_open(Panel::Skills) && !*was_open;
    *was_open = open.is_open(Panel::Skills);
    if experience.is_changed() || opening {
        *stale = true;
    }
    if !*stale || !open.is_open(Panel::Skills) {
        return;
    }
    *stale = false;

    for (entity, body, children) in &bodies {
        if body.0 != Panel::Skills {
            continue;
        }
        super::clear_body(&mut commands, children);
        let list = commands.spawn(column(theme::ROW_GAP)).id();
        let shown = standings(&experience);
        for (category, heading) in CATEGORIES {
            let mut held = shown.iter().filter(|s| s.category == category).peekable();
            if held.peek().is_none() {
                continue;
            }
            let title = commands
                .spawn(label(i18n.get(heading), theme::SMALL_TEXT, theme::FAINT))
                .id();
            commands.entity(list).add_child(title);
            for standing in held {
                let line = commands
                    .spawn((
                        row(theme::GAP * 2.0),
                        children![
                            fixed_label(standing.name, theme::TEXT, theme::INK, NAME_WIDTH),
                            label(format!("{:>2}", standing.level), theme::TEXT, theme::ACCENT),
                            (
                                Node {
                                    width: Val::Px(BAR_WIDTH),
                                    height: Val::Px(BAR_HEIGHT),
                                    ..default()
                                },
                                BackgroundColor(theme::CELL_EMPTY),
                                children![(
                                    Node {
                                        width: Val::Percent(standing.through * 100.0),
                                        height: Val::Percent(100.0),
                                        ..default()
                                    },
                                    BackgroundColor(theme::ACCENT),
                                )],
                            ),
                            label(
                                i18n.count(skills::XP, standing.xp, &[]),
                                theme::SMALL_TEXT,
                                theme::FAINT
                            ),
                        ],
                    ))
                    .id();
                commands.entity(list).add_child(line);
            }
        }
        commands.entity(entity).add_child(list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experience_reads_as_xp() {
        let i18n = crate::i18n::english();
        for xp in [0, 1, 75] {
            assert_eq!(i18n.count(skills::XP, xp, &[]), format!("{xp} xp"));
        }
    }

    #[test]
    fn mining_is_listed_from_nought() {
        let shown = standings(&Experience::default());
        let mining = shown
            .iter()
            .find(|standing| standing.name == "Mining")
            .expect("mining is not listed");
        assert_eq!((mining.level, mining.xp, mining.through), (0, 0, 0.0));
    }

    #[test]
    fn experience_shows_as_a_level_and_the_way_into_the_next() {
        let mut experience = Experience::default();
        experience.0.insert("mining".into(), 75);
        let shown = standings(&experience);
        let mining = shown
            .iter()
            .find(|standing| standing.name == "Mining")
            .unwrap();
        assert_eq!(mining.level, 1);
        assert!(mining.through > 0.0 && mining.through < 1.0);
    }

    #[test]
    fn another_games_trades_are_not_listed() {
        let shown = standings(&Experience::default());
        for name in ["Engineering", "Mercenary", "Necromancy"] {
            assert!(shown.iter().all(|standing| standing.name != name), "{name}");
        }
    }

    #[test]
    fn every_category_the_world_pays_in_is_listed() {
        let shown = standings(&Experience::default());
        for name in ["Mining", "Smithing", "Thievery", "Swordsmanship", "Sorcery"] {
            assert!(shown.iter().any(|s| s.name == name), "{name} is not listed");
        }
        for standing in &shown {
            assert!(
                CATEGORIES.iter().any(|(c, _)| *c == standing.category),
                "{} sits in no heading",
                standing.name
            );
        }
    }
}
