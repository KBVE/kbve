//! The quest journal: what the player has under way, with its step and
//! counts, then what they have finished.

use bevy::prelude::*;
use kbve_i18n::I18n;
use rareicon_world::quests::{self, Journal, Wanted};

use super::widget::label;
use super::{Body, Panel, theme};
use crate::GameSet;
use crate::i18n::keys::journal as words;

const WIDTH: f32 = 260.0;

pub struct JournalPanelPlugin;

impl Plugin for JournalPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(GameSet::Present));
    }
}

struct Entry {
    title: String,
    step: Option<&'static str>,
    wanted: Wanted,
}

/// A quest whose row is gone is left out of both lists.
fn under_way(journal: &Journal) -> Vec<Entry> {
    journal
        .open
        .iter()
        .filter_map(|open| {
            let quest = quests::quest(&open.quest)?;
            let (title, wanted) = quests::told(open, quest)?;
            let step = quest.steps.get(usize::from(open.step))?;
            Some(Entry {
                title,
                step: step.title.as_deref(),
                wanted,
            })
        })
        .collect()
}

fn finished(journal: &Journal) -> Vec<&'static str> {
    journal
        .done
        .iter()
        .filter_map(|slug| Some(quests::quest(slug)?.title.as_str()))
        .collect()
}

#[derive(Component)]
struct Page;

fn fill(
    mut commands: Commands,
    me: Option<Res<crate::net::Me>>,
    journals: Query<(Entity, Ref<Journal>)>,
    open: Res<super::Open>,
    bodies: Query<(Entity, &Body, Option<&Children>)>,
    mut was_open: Local<bool>,
    mut shown: Local<Option<Entity>>,
    i18n: Res<I18n>,
) {
    let opening = open.is_open(Panel::Journal) && !*was_open;
    *was_open = open.is_open(Panel::Journal);
    if !*was_open {
        return;
    }
    let me = me.map(|me| me.0.player_id);
    let found = journals
        .iter()
        .find(|(_, journal)| Some(journal.player) == me);
    let held = found.as_ref().map(|(entity, _)| *entity);
    let changed = found
        .as_ref()
        .is_some_and(|(_, journal)| journal.is_changed());
    if !opening && !changed && *shown == held {
        return;
    }
    *shown = held;

    let (taken, done) = match &found {
        Some((_, journal)) => (under_way(journal), finished(journal)),
        None => (Vec::new(), Vec::new()),
    };
    for (entity, body, children) in &bodies {
        if body.0 != Panel::Journal {
            continue;
        }
        super::clear_body(&mut commands, children);
        let page = commands
            .spawn((
                Page,
                Node {
                    width: Val::Px(WIDTH),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(theme::ROW_GAP),
                    ..default()
                },
            ))
            .with_children(|page| {
                if taken.is_empty() && done.is_empty() {
                    page.spawn(label(i18n.get(words::EMPTY), theme::TEXT, theme::FAINT));
                }
                if !taken.is_empty() {
                    page.spawn(label(
                        i18n.get(words::OPEN),
                        theme::SMALL_TEXT,
                        theme::FAINT,
                    ));
                }
                for entry in &taken {
                    page.spawn(label(entry.title.clone(), theme::TEXT, theme::ACCENT));
                    if let Some(step) = entry.step {
                        page.spawn(label(step, theme::TEXT, theme::INK));
                    }
                    for (what, have, need) in &entry.wanted {
                        let said = i18n.fmt(
                            words::OBJECTIVE,
                            &[("what", what), ("have", have), ("need", need)],
                        );
                        page.spawn(label(said, theme::SMALL_TEXT, theme::INK));
                    }
                }
                if !done.is_empty() {
                    page.spawn(label(
                        i18n.get(words::DONE),
                        theme::SMALL_TEXT,
                        theme::FAINT,
                    ));
                }
                for title in &done {
                    page.spawn(label(*title, theme::TEXT, theme::INK));
                }
            })
            .id();
        commands.entity(entity).add_child(page);
    }
}

#[cfg(test)]
mod tests {
    use mmorpg_net::JoinAccepted;
    use rareicon_world::quests::{FIRST, Underway};

    use super::*;
    use crate::net::Me;
    use crate::ui::{Open, toggle_panels};

    const EMPTY: &str = "No quests yet. Talk to the people you meet.";

    fn begun(player: u64, step: u16) -> Journal {
        Journal {
            player,
            open: vec![Underway {
                quest: FIRST.into(),
                step,
                counts: vec![0],
            }],
            done: Vec::new(),
        }
    }

    fn game() -> App {
        let mut app = App::new();
        app.insert_resource(crate::i18n::english())
            .insert_resource(Me(JoinAccepted {
                player_id: 7,
                name: "guest".into(),
                guest: true,
            }))
            .init_resource::<Open>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (toggle_panels, fill).chain());
        app.world_mut().spawn(Body(Panel::Journal));
        app.world_mut().spawn(Body(Panel::Skills));
        app
    }

    fn press_j(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyJ);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn pages(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut pages = world.query_filtered::<Entity, With<Page>>();
        pages.iter(world).collect()
    }

    fn lines(app: &mut App) -> Vec<String> {
        let pages = pages(app);
        assert_eq!(pages.len(), 1, "one page, on the journal's body alone");
        let world = app.world();
        let children = world.get::<Children>(pages[0]).expect("a written page");
        children
            .iter()
            .map(|line| world.get::<Text>(line).expect("a line of text").0.clone())
            .collect()
    }

    #[test]
    fn j_opens_the_journal_and_shuts_it() {
        let mut app = game();
        app.update();
        assert!(pages(&mut app).is_empty(), "written while shut");
        press_j(&mut app);
        assert!(app.world().resource::<Open>().is_open(Panel::Journal));
        assert_eq!(pages(&mut app).len(), 1);
        press_j(&mut app);
        assert!(!app.world().resource::<Open>().is_open(Panel::Journal));
    }

    #[test]
    fn a_journal_with_nothing_in_it_says_so() {
        let mut app = game();
        press_j(&mut app);
        assert_eq!(lines(&mut app), [EMPTY], "no journal yet");
        app.world_mut().spawn(Journal {
            player: 7,
            ..default()
        });
        app.update();
        assert_eq!(lines(&mut app), [EMPTY]);
    }

    #[test]
    fn open_quests_come_before_finished_ones() {
        let mut journal = begun(7, 1);
        journal.done = vec![FIRST.into(), "no-such-quest".into()];
        let mut app = game();
        app.world_mut().spawn(journal);
        press_j(&mut app);
        assert_eq!(
            lines(&mut app),
            [
                "Under way",
                "First Steps",
                "Chop a tree",
                "Take your axe to a tree for a log  0/1",
                "Finished",
                "First Steps",
            ]
        );
    }

    #[test]
    fn an_open_page_follows_the_journal() {
        let mut app = game();
        let held = app.world_mut().spawn(begun(7, 0)).id();
        press_j(&mut app);
        assert_eq!(lines(&mut app)[2], "Pick a flower");

        app.world_mut().entity_mut(held).insert(begun(7, 1));
        app.update();
        assert_eq!(lines(&mut app)[2], "Chop a tree");

        app.world_mut().entity_mut(held).insert(Journal {
            player: 7,
            open: Vec::new(),
            done: vec![FIRST.into()],
        });
        app.update();
        assert_eq!(lines(&mut app), ["Finished", "First Steps"]);

        app.world_mut().despawn(held);
        app.update();
        assert_eq!(lines(&mut app), [EMPTY]);
    }

    #[test]
    fn a_page_is_rewritten_only_while_open_and_for_its_own_player() {
        let mut app = game();
        let held = app.world_mut().spawn(begun(7, 0)).id();
        let other = app.world_mut().spawn(begun(8, 0)).id();
        press_j(&mut app);
        let first = pages(&mut app);
        app.update();
        app.world_mut().entity_mut(other).insert(begun(8, 1));
        app.update();
        assert_eq!(pages(&mut app), first);

        press_j(&mut app);
        app.world_mut().entity_mut(held).insert(begun(7, 1));
        app.update();
        assert_eq!(pages(&mut app), first, "rewritten while shut");
        press_j(&mut app);
        assert_eq!(lines(&mut app)[2], "Chop a tree");
    }
}
