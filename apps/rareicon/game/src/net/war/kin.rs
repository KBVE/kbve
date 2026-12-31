//! A double click on a squad takes every squad of ours on screen of its kind:
//! what most of its bodies are raised to do, by their rows' calling. A squad's
//! calling is the client's to read off the bodies it was sent.

use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use mmorpg_net::NpcId;
use rareicon_world::array;

use super::{CLICK, CLICK_REACH, DOUBLE_TAP, Order, panel, under};
use crate::ui::map::WorldMap;
use crate::ui::options::Showing;
use crate::ui::pointed::Pointed;

/// The calling a body's row names, by its ref.
pub(super) fn calling_of(npc: &NpcId) -> Option<&'static str> {
    let calling = rareicon_world::sheet::NpcId(npc.0).calling()?;
    Some(calling.r#ref.as_str())
}

/// What most of `callings` are, the first by ref on a tie so a squad split
/// down the middle is one kind every frame.
pub(super) fn kind(callings: impl Iterator<Item = Option<&'static str>>) -> Option<&'static str> {
    let mut counted: Vec<(&'static str, usize)> = Vec::new();
    for calling in callings.flatten() {
        match counted.iter_mut().find(|(one, _)| *one == calling) {
            Some((_, count)) => *count += 1,
            None => counted.push((calling, 1)),
        }
    }
    counted
        .into_iter()
        .max_by(|(one, many), (other, more)| many.cmp(more).then(other.cmp(one)))
        .map(|(calling, _)| calling)
}

/// The squads of `bodies`, by squad, calling and whether it is on screen, that
/// are of `squad`'s kind and have a body on screen. A squad whose kind nobody
/// can read is alike only to itself.
fn alike(squad: u8, bodies: &[(u8, Option<&'static str>, bool)]) -> Vec<u8> {
    let mut by_squad: HashMap<u8, Vec<Option<&'static str>>> = HashMap::default();
    for (one, calling, _) in bodies {
        by_squad.entry(*one).or_default().push(*calling);
    }
    let kinds: HashMap<u8, Option<&'static str>> = by_squad
        .into_iter()
        .map(|(one, callings)| (one, kind(callings.into_iter())))
        .collect();
    let Some(wanted) = kinds.get(&squad).copied().flatten() else {
        return vec![squad];
    };
    let mut taken: Vec<u8> = bodies
        .iter()
        .filter(|(one, _, shown)| *shown && kinds.get(one).copied().flatten() == Some(wanted))
        .map(|(one, ..)| *one)
        .collect();
    taken.push(squad);
    taken.sort_unstable();
    taken.dedup();
    taken
}

/// Whether clicks belong to a line or a charge, whose squads are the chosen.
fn lining(order: &Order) -> bool {
    order.drawing.is_some() || order.charging || order.spent
}

/// After `command` has taken a click's squad: the same squad clicked again
/// within a double tap takes its kind. A drag, a held Shift or Ctrl, or a
/// click on a general starts nothing.
#[allow(clippy::too_many_arguments)]
pub(super) fn double_click(
    time: Res<Time<Real>>,
    showing: Res<Showing>,
    map: Res<WorldMap>,
    panel: Query<&Pointed, With<panel::OnPanel>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    npcs: Query<&NpcId>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut order: ResMut<Order>,
    mut pressed_at: Local<Option<Vec2>>,
    mut last: Local<Option<(u8, f64)>>,
) {
    for press in buttons.read() {
        if press.button != MouseButton::Left {
            continue;
        }
        if showing.0 || map.shown() || panel::over(&panel) || lining(&order) {
            *pressed_at = None;
            *last = None;
            continue;
        }
        let Some(cursor) = order.cursor else {
            continue;
        };
        if press.state == ButtonState::Pressed {
            *pressed_at = Some(cursor);
            continue;
        }
        let clicked = pressed_at
            .take()
            .is_some_and(|from| from.distance(cursor) < CLICK);
        let reach = crate::iso::art_pixel().unwrap_or(1.0) * CLICK_REACH;
        let bodies = order.seen.iter().map(|one| (one.squad, one.figure));
        let squad = under(cursor, bodies, reach)
            .filter(|squad| array::general_numbered(*squad).is_none())
            .filter(|_| clicked && !order.adding() && !order.keeping());
        let Some(squad) = squad else {
            *last = None;
            continue;
        };
        let now = time.elapsed_secs_f64();
        let again = last.is_some_and(|(was, then)| was == squad && now - then <= DOUBLE_TAP);
        if !again {
            *last = Some((squad, now));
            continue;
        }
        *last = None;
        let screen = windows.single().map_or(Rect::default(), |window| {
            Rect::new(0.0, 0.0, window.width(), window.height())
        });
        let bodies: Vec<(u8, Option<&'static str>, bool)> = order
            .seen
            .iter()
            .filter(|one| array::general_numbered(one.squad).is_none())
            .map(|one| {
                let calling = npcs.get(one.body).ok().and_then(calling_of);
                (one.squad, calling, screen.contains(one.figure.center()))
            })
            .collect();
        order.chosen = alike(squad, &bodies);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squad_is_what_most_of_it_is_and_a_tie_goes_the_same_way_each_time() {
        let squad = [Some("scout"), Some("mage"), Some("scout"), None];
        assert_eq!(kind(squad.into_iter()), Some("scout"));
        let even = [Some("scout"), Some("mage")];
        assert_eq!(kind(even.into_iter()), Some("mage"));
        assert_eq!(
            kind([Some("mage"), Some("scout")].into_iter()),
            Some("mage")
        );
        assert_eq!(kind([None, None].into_iter()), None);
    }

    #[test]
    fn a_double_click_takes_every_squad_of_its_kind_on_screen_and_no_other() {
        let bodies = [
            (0, Some("scout"), true),
            (0, Some("scout"), true),
            (1, Some("mage"), true),
            (2, Some("scout"), true),
            (2, Some("scout"), false),
            (2, Some("mage"), false),
            (3, Some("scout"), false),
            (4, Some("scout"), true),
            (4, Some("mage"), true),
            (4, Some("mage"), true),
        ];
        assert_eq!(
            alike(0, &bodies),
            vec![0, 2],
            "off screen or of another kind"
        );
        assert_eq!(alike(1, &bodies), vec![1, 4]);
    }

    #[test]
    fn clicks_while_a_line_is_drawn_or_a_charge_is_set_are_not_double_clicks() {
        let mut order = crate::net::war::tests::with_generals();
        assert!(!lining(&order));
        order.charging = true;
        assert!(lining(&order));
        order.charging = false;
        super::super::beats::key(&mut order, KeyCode::KeyP);
        assert!(order.drawing.is_some(), "the patrol key drew nothing");
        assert!(lining(&order));
    }

    fn click(app: &mut App) {
        let window = app.world_mut().spawn_empty().id();
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state,
                window,
            });
            app.update();
        }
    }

    #[test]
    fn the_click_that_lands_a_charge_is_no_first_click() {
        let mut app = crate::net::war::tests::commanding();
        app.add_systems(Update, double_click.after(super::super::command));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        let scout = NpcId(rareicon_world::sheet::NpcId::of("goblin-scout").0);
        let at = Vec2::new(100.0, 100.0);
        let seen = [(3, at), (4, Vec2::new(200.0, 100.0))].map(|(squad, at)| {
            let body = app.world_mut().spawn(scout).id();
            super::super::Seen {
                body,
                squad,
                at,
                figure: Rect::from_center_size(at, Vec2::splat(10.0)),
            }
        });
        let mut order = app.world_mut().resource_mut::<Order>();
        order.seen = seen.to_vec();
        order.cursor = Some(at);
        order.charging = true;
        click(&mut app);
        click(&mut app);
        assert_eq!(
            app.world().resource::<Order>().chosen,
            vec![3],
            "the charge's click and the next made a double click"
        );
        click(&mut app);
        assert_eq!(app.world().resource::<Order>().chosen, vec![3, 4]);
    }

    #[test]
    fn a_squad_of_no_kind_is_alike_only_to_itself() {
        let bodies = [(0, None, true), (1, None, true)];
        assert_eq!(alike(1, &bodies), vec![1]);
    }
}
