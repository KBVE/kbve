use bevy::prelude::*;
use kbve_i18n::I18n;

use super::widget::{column, fixed_label, label};
use super::{Body, Panel, theme};
use crate::i18n::keys::help;
use crate::input::{Action, Bindings, CanSneak, Touched};
use crate::touch::Press;

/// Keys come from the modules that own them, so a rebinding cannot leave this stale.
pub fn controls(i18n: &I18n, bound: &Bindings) -> Vec<(String, &'static str)> {
    // The debug name is only the fallback: it calls `/` "Slash", which reads
    // as the swing of that name.
    let key = |code: KeyCode| match crate::input::label_of(code) {
        "?" => format!("{code:?}").trim_start_matches("Key").to_string(),
        label => label.to_string(),
    };
    let key_for = |action| bound.label(action).to_string();
    let mut listed = vec![
        (
            [Action::Up, Action::Left, Action::Down, Action::Right]
                .map(|way| bound.label(way))
                .join(" "),
            help::MOVE,
        ),
        (key_for(crate::input::Action::Run), help::RUN),
        (i18n.get(help::key::WHEEL).to_string(), help::ZOOM),
        (key_for(crate::input::Action::Work), help::WORK),
        (key_for(crate::input::Action::Slash), help::SLASH),
        (key_for(crate::input::Action::Rage), help::RAGE),
    ];
    for panel in Panel::ALL {
        let Some(pressed) = panel.key() else {
            continue;
        };
        listed.push((key(pressed), described(panel)));
    }
    listed.push((key_for(crate::input::Action::Open), help::OPEN));
    // Only a build that can sign in claims the key, and only a desktop build
    // can: the browser signs a player in on the page.
    #[cfg(all(feature = "login", not(target_arch = "wasm32")))]
    listed.push((key(crate::net::signin::KEY), help::SIGN_IN));
    listed.push((key(crate::ui::map::TOGGLE), help::MAP));
    listed.push((i18n.get(help::key::ESCAPE).to_string(), help::SHUT_ALL));
    listed.push((key_for(crate::input::Action::Ready), help::READY));
    listed.push((key_for(crate::input::Action::Stance), help::STANCE));
    listed.push((key_for(crate::input::Action::Sneak), help::SNEAK));
    listed.push((key_for(crate::input::Action::Sit), help::SIT));
    listed
}

/// What a thumb has instead of keys: the stick, its rim, the pinch, and the
/// pads as drawn.
pub fn touch_controls(i18n: &I18n, can_sneak: bool) -> Vec<(String, &'static str)> {
    let mut listed = vec![
        (i18n.get(help::key::STICK).to_string(), help::MOVE),
        (i18n.get(help::key::RIM).to_string(), help::RUN),
        (i18n.get(help::key::PINCH).to_string(), help::ZOOM),
    ];
    listed.extend(
        crate::touch::pads(can_sneak)
            .filter_map(|(text, press)| Some((i18n.get(text).to_string(), pressed(press)?))),
    );
    listed
}

fn pressed(press: Press) -> Option<&'static str> {
    Some(match press {
        Press::Act(Action::Work) => help::WORK,
        Press::Act(Action::Slash) => help::SLASH,
        Press::Act(Action::Rage) => help::RAGE,
        Press::Act(Action::Ready) => help::READY,
        Press::Act(Action::Sit) => help::SIT,
        Press::Act(Action::Sneak) => help::SNEAK,
        Press::Act(_) => return None,
        Press::Open(panel) => described(panel),
        Press::Map => help::MAP,
        Press::Back => help::SHUT_ALL,
    })
}

fn described(panel: Panel) -> &'static str {
    match panel {
        Panel::Character => help::panel::CHARACTER,
        Panel::Bag => help::panel::BAG,
        Panel::Skills => help::panel::SKILLS,
        Panel::Help => help::panel::HELP,
        Panel::Goods => help::panel::GOODS,
        Panel::Mail => help::panel::MAIL,
        Panel::Journal => help::panel::JOURNAL,
    }
}

/// A player new to the world is shown the controls once, as they are given
/// their first quest. Never over a war, which takes the Escape that would shut
/// them.
pub fn introduce(
    war: Option<Res<crate::front::WarSim>>,
    me: Option<Res<crate::net::Me>>,
    journals: Query<&rareicon_world::quests::Journal>,
    mut open: ResMut<super::Open>,
    mut seen: Local<bool>,
) {
    if *seen || war.is_some() {
        return;
    }
    let me = me.map(|me| me.0.player_id);
    let Some(journal) = journals.iter().find(|journal| Some(journal.player) == me) else {
        return;
    };
    *seen = true;
    if fresh(journal) && !open.is_open(Panel::Help) {
        open.toggle(Panel::Help);
    }
}

/// Nothing done, and the first quest untouched.
fn fresh(journal: &rareicon_world::quests::Journal) -> bool {
    journal.done.is_empty()
        && matches!(journal.open.as_slice(), [first]
            if first.quest == rareicon_world::quests::FIRST
                && first.step == 0
                && first.counts.iter().all(|count| *count == 0))
}

#[derive(Component)]
pub struct HelpList;

/// The Help window's rows, rebuilt when a finger first lands, stealth comes
/// or goes, or a key is rebound.
pub fn fill(
    mut commands: Commands,
    bodies: Query<(Entity, &Body)>,
    added: Query<(), Added<Body>>,
    lists: Query<Entity, With<HelpList>>,
    i18n: Res<I18n>,
    bound: Res<Bindings>,
    touched: Option<Res<Touched>>,
    can_sneak: Option<Res<CanSneak>>,
) {
    let changed = bound.is_changed()
        || touched.as_ref().is_some_and(|touched| touched.is_changed())
        || can_sneak.as_ref().is_some_and(|can| can.is_changed());
    if added.is_empty() && !changed {
        return;
    }
    for list in &lists {
        commands.entity(list).despawn();
    }
    let rows = match touched.is_some_and(|touched| touched.0) {
        true => touch_controls(&i18n, can_sneak.is_some_and(|can| can.0)),
        false => controls(&i18n, &bound),
    };
    for (entity, body) in &bodies {
        if body.0 != Panel::Help {
            continue;
        }
        let list = commands
            .spawn((HelpList, column(theme::ROW_GAP * 0.6)))
            .id();
        for (keys, what) in &rows {
            let line = commands
                .spawn((
                    super::widget::row(theme::GAP * 2.0),
                    children![
                        fixed_label(keys.clone(), theme::TEXT, theme::ACCENT, 64.0),
                        label(i18n.get(what), theme::TEXT, theme::INK),
                    ],
                ))
                .id();
            commands.entity(list).add_child(line);
        }
        commands.entity(entity).add_child(list);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thumb_is_told_of_the_stick_and_the_pads_and_not_of_keys() {
        let i18n = crate::i18n::english();
        let listed = touch_controls(&i18n, true);
        let named = |name: &str| listed.iter().any(|(keys, _)| keys == name);
        assert!(named("Stick") && named("Pinch") && named("Slash") && named("Sneak"));
        assert!(!named("Shift") && !named("/") && !named("Escape"));
        assert!(!named("touch.slash"), "a pad's key shown untranslated");
        assert!(
            !touch_controls(&i18n, false)
                .iter()
                .any(|(keys, _)| keys == "Sneak")
        );
        assert_eq!(
            listed.len(),
            3 + crate::touch::pads(true).count(),
            "a drawn pad is missing from the list"
        );
        for (keys, what) in &listed {
            assert_ne!(i18n.get(what), *what, "{keys} does nothing");
        }
    }

    #[test]
    fn the_first_touch_replaces_the_list_with_one_for_a_thumb() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(crate::i18n::english())
            .init_resource::<Bindings>()
            .init_resource::<Touched>()
            .add_systems(Startup, |mut commands: Commands| {
                commands.spawn(Body(Panel::Help));
            })
            .add_systems(Update, fill);
        let rows = |app: &mut App| {
            let world = app.world_mut();
            let lists: Vec<Entity> = world
                .query_filtered::<Entity, With<HelpList>>()
                .iter(world)
                .collect();
            assert_eq!(lists.len(), 1);
            world.get::<Children>(lists[0]).map_or(0, |rows| rows.len())
        };
        app.update();
        let english = crate::i18n::english();
        assert_eq!(
            rows(&mut app),
            controls(&english, &Bindings::default()).len()
        );
        app.world_mut().resource_mut::<Touched>().0 = true;
        app.update();
        assert_eq!(rows(&mut app), touch_controls(&english, false).len());
    }

    #[test]
    fn every_window_is_listed() {
        let listed = controls(&crate::i18n::english(), &Bindings::default());
        for panel in Panel::ALL {
            // Neither has a key of its own: goods open beside a cart or a
            // shop, letters at a post box.
            let wanted = match panel {
                Panel::Goods => help::OPEN,
                Panel::Mail => help::WORK,
                _ => described(panel),
            };
            assert!(
                listed.iter().any(|(_, what)| *what == wanted),
                "{panel:?} is not in the list"
            );
        }
    }

    #[test]
    fn the_journal_is_listed_on_j() {
        let listed = controls(&crate::i18n::english(), &Bindings::default());
        let journal = listed
            .iter()
            .find(|(_, what)| *what == help::panel::JOURNAL)
            .expect("the journal is not in the list");
        assert_eq!(journal.0, "J");
    }

    #[test]
    fn the_help_key_is_drawn_as_the_key_and_not_its_name() {
        let listed = controls(&crate::i18n::english(), &Bindings::default());
        let help = listed
            .iter()
            .find(|(_, what)| *what == help::panel::HELP)
            .expect("the list lists itself");
        assert_eq!(help.0, "/");
        assert!(listed.iter().all(|(keys, _)| keys != "?"), "{listed:?}");
    }

    #[test]
    fn the_list_reads_cleanly() {
        let i18n = crate::i18n::english();
        let listed = controls(&i18n, &Bindings::default());
        for (at, (keys, what)) in listed.iter().enumerate() {
            assert!(!keys.is_empty(), "a line has no key");
            assert_ne!(i18n.get(what), *what, "{keys} does nothing");
            assert!(
                !listed[..at].iter().any(|(other, _)| other == keys),
                "{keys} is listed twice"
            );
        }
    }

    #[test]
    fn a_rebound_key_is_the_one_listed() {
        let mut bound = Bindings::default();
        let i18n = crate::i18n::english();
        assert_eq!(controls(&i18n, &bound)[0].0, "W A S D");
        bound.rebind(Action::Up, vec![KeyCode::KeyZ]);
        bound.rebind(Action::Slash, vec![KeyCode::KeyH]);
        let listed = controls(&i18n, &bound);
        assert_eq!(listed[0].0, "Z A S D");
        assert!(listed.contains(&("H".to_string(), help::SLASH)));
    }

    #[test]
    fn only_a_new_journal_opens_the_controls() {
        use rareicon_world::quests::{FIRST, Journal, Underway};
        let new = Journal {
            player: 7,
            open: vec![Underway {
                quest: FIRST.into(),
                step: 0,
                counts: vec![0],
            }],
            done: Vec::new(),
        };
        assert!(fresh(&new));
        let mut on = new.clone();
        on.open[0].step = 1;
        assert!(!fresh(&on));
        let mut back = new.clone();
        back.done.push("other".into());
        assert!(!fresh(&back));
        assert!(!fresh(&Journal::default()));
    }

    #[test]
    fn the_controls_wait_out_a_war_and_open_in_the_world_after() {
        use crate::ui::Open;
        use rareicon_world::quests::{FIRST, Journal, Underway};
        let mut app = App::new();
        app.init_resource::<Open>()
            .insert_resource(crate::front::WarSim)
            .insert_resource(crate::net::Me(mmorpg_net::JoinAccepted {
                player_id: 7,
                name: "guest".into(),
                guest: true,
            }))
            .add_systems(Update, introduce);
        app.world_mut().spawn(Journal {
            player: 7,
            open: vec![Underway {
                quest: FIRST.into(),
                step: 0,
                counts: vec![0],
            }],
            done: Vec::new(),
        });
        app.update();
        assert!(!app.world().resource::<Open>().is_open(Panel::Help));
        app.world_mut().remove_resource::<crate::front::WarSim>();
        app.update();
        assert!(app.world().resource::<Open>().is_open(Panel::Help));
    }
}
