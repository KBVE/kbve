//! A small card at the cursor over a squad: ours as the roll tells of them,
//! and the enemy's only as far as their bodies are in sight, since nothing
//! else of theirs is sent.

use bevy::prelude::*;
use bevy::text::FontSize;
use kbve_i18n::I18n;
use mmorpg_net::dim2::{BeatKind, Downed, SquadDoing, SquadStance};
use mmorpg_net::{Health, NpcId};
use rareicon_world::array;
use rareicon_world::squad::SCOUTS;

use super::kin::{calling_of, kind};
use super::{CLICK_REACH, Order, panel, set_shown, under};
use crate::i18n::keys::war;
use crate::iso::outline::Figures;
use crate::net::bodies::Dressed;
use crate::ui::map::WorldMap;
use crate::ui::pointed::Pointed;
use crate::ui::theme;

#[derive(Component)]
pub(super) struct Tip;

/// Window pixels from the cursor to the card's corner, clear of the pointer.
const FROM_CURSOR: Vec2 = Vec2::new(16.0, 18.0);

/// Art pixels from the cursor an enemy's feet are worth asking its figure of:
/// most of a soldier's height.
pub(super) const NEAR_FEET: f32 = 40.0;

/// Which squad the cursor is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    Ours(u8),
    Theirs(u8),
}

pub(super) fn raise(mut commands: Commands) {
    commands.spawn((
        Tip,
        Text::default(),
        TextFont {
            font_size: FontSize::Px(theme::SMALL_TEXT),
            ..default()
        },
        TextColor(theme::INK),
        Node {
            position_type: PositionType::Absolute,
            padding: UiRect::all(Val::Px(theme::GAP)),
            border_radius: BorderRadius::all(Val::Px(theme::RADIUS / 2.0)),
            display: Display::None,
            ..default()
        },
        BackgroundColor(theme::PLATE),
        GlobalZIndex(theme::MENU_LAYER - 1),
    ));
}

fn stance_word(stance: SquadStance) -> &'static str {
    match stance {
        SquadStance::Aggressive => war::AGGRESSIVE,
        SquadStance::Guarding => war::GUARDING,
        SquadStance::Defensive => war::DEFENSIVE,
    }
}

/// What the card says of `over`, the squad's calling by name and, for the
/// enemy, how many of it are in sight.
fn told(i18n: &I18n, order: &Order, over: Over, calling: Option<&str>, in_sight: usize) -> String {
    let named = |line: String| match calling {
        Some(calling) => format!("{line} · {calling}"),
        None => line,
    };
    match over {
        Over::Theirs(number) => match array::general_numbered(number) {
            Some(_) => i18n.get(war::ENEMY_GENERAL).to_string(),
            None => {
                let head = named(i18n.fmt(war::ENEMY_SQUAD, &[("number", &(number + 1))]));
                let seen = i18n.fmt(war::IN_SIGHT, &[("count", &in_sight)]);
                format!("{head}\n{seen}")
            }
        },
        Over::Ours(number) => match array::general_numbered(number) {
            Some(nth) => {
                let mut general = order.roll.iter().flat_map(|roll| &roll.generals);
                let Some(general) = general.find(|one| one.nth == nth) else {
                    return String::new();
                };
                let head = i18n.fmt(war::GENERAL, &[("name", &general.name)]);
                match general.up {
                    true => head,
                    false => format!("{head}\n{}", i18n.get(war::DOWN)),
                }
            }
            None => {
                let called = match array::rides_out(number) {
                    true => war::OUTRIDERS,
                    false => war::SQUAD,
                };
                let head = named(i18n.fmt(called, &[("number", &(number + 1))]));
                let mut squads = order.roll.iter().flat_map(|roll| &roll.squads);
                let Some(squad) = squads.find(|one| one.squad == number) else {
                    return head;
                };
                let standing = i18n.fmt(
                    war::STANDING,
                    &[("standing", &squad.standing), ("total", &SCOUTS)],
                );
                let doing = match squad.doing {
                    _ if squad.broken => i18n.get(war::RUNNING).to_string(),
                    SquadDoing::Stand => i18n.get(war::DOING_STAND).to_string(),
                    SquadDoing::March => i18n.get(war::DOING_MARCH).to_string(),
                    SquadDoing::Hold => i18n.get(war::DOING_HOLD).to_string(),
                    SquadDoing::Attack(foe) => match array::general_numbered(foe) {
                        Some(_) => i18n.get(war::DOING_ATTACK_GENERAL).to_string(),
                        None => i18n.fmt(war::DOING_ATTACK, &[("number", &(foe + 1))]),
                    },
                    SquadDoing::Beat(BeatKind::Patrol) => i18n.get(war::DOING_PATROL).to_string(),
                    SquadDoing::Beat(BeatKind::Border) => i18n.get(war::DOING_BORDER).to_string(),
                    SquadDoing::Beat(BeatKind::Route) => i18n.get(war::DOING_ROUTE).to_string(),
                    SquadDoing::Guard(nth) => {
                        let general = order.up().find(|one| one.nth == nth);
                        let name = general.map_or("", |one| one.name.as_str());
                        i18n.fmt(war::DOING_GUARD, &[("name", &name)])
                    }
                };
                let stance = i18n.get(stance_word(squad.stance));
                format!("{head}\n{standing}\n{stance} / {doing}")
            }
        },
    }
}

/// An enemy body in sight, as the card reads it.
type Foe = (
    Entity,
    &'static mmorpg_net::dim2::Soldier,
    &'static Transform,
    &'static Health,
    Option<&'static NpcId>,
);

/// What is pinned and where its card stands: nowhere while the map is up.
fn off_the_map(pinned: Option<(Over, Vec2)>, map: &WorldMap) -> (Option<Over>, Option<Vec2>) {
    pinned.filter(|_| !map.shown()).unzip()
}

/// Keeps the card on what the cursor is over, or with hover cards off in the
/// options, on what was last right-clicked until Escape or a right-click on
/// nothing: ours by what a click would take, and the enemy's by the nearest
/// figure drawn. Only an enemy whose feet are near the cursor is asked for its
/// figure.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    order: Res<Order>,
    i18n: Res<I18n>,
    scale: Res<UiScale>,
    ours: Query<&NpcId>,
    foes: Query<Foe, (With<Dressed>, Without<Downed>)>,
    figures: Figures,
    map: Res<WorldMap>,
    panel: Query<&Pointed, With<panel::OnPanel>>,
    mut tips: Query<(&mut Node, &mut Text), With<Tip>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cues: Option<Res<crate::ui::options::WarCues>>,
    mut pinned: Local<Option<(Over, Vec2)>>,
) {
    let Ok((mut node, mut text)) = tips.single_mut() else {
        return;
    };
    let side = order.tally.map(|tally| tally.side);
    let art = crate::iso::art_pixel().unwrap_or(1.0);
    let covered = map.shown() || panel::over(&panel);
    let cursor = order
        .cursor
        .filter(|_| !covered && order.drag.is_none() && order.aiming.is_none());
    let theirs = || {
        let cursor = cursor?;
        let near = foes
            .iter()
            .filter(|(_, soldier, _, health, _)| Some(soldier.side) != side && !health.is_dead())
            .filter_map(|(body, soldier, at, ..)| {
                let feet = crate::iso::on_the_ground(at.translation.truncate());
                let feet = crate::iso::scene_to_window(feet, 0.0)?;
                if feet.distance(cursor) > NEAR_FEET * art {
                    return None;
                }
                Some((soldier.squad, figures.drawn(body)?))
            });
        under(cursor, near, art * CLICK_REACH)
    };
    let pointed = match (side, cursor, order.hover) {
        (None, ..) | (_, None, _) => None,
        (_, _, Some(squad)) => Some(Over::Ours(squad)),
        (_, _, None) => theirs().map(Over::Theirs),
    };
    let (over, at) = match cues.is_none_or(|cues| cues.card_on_hover) {
        true => {
            *pinned = None;
            (pointed, cursor)
        }
        false => {
            if side.is_none() || keys.just_pressed(KeyCode::Escape) {
                *pinned = None;
            }
            if buttons.just_pressed(MouseButton::Right) && !covered {
                *pinned = pointed.zip(cursor);
            }
            off_the_map(*pinned, &map)
        }
    };
    let said = over.map(|over| {
        let (calling, in_sight) = match over {
            Over::Ours(squad) => {
                let bodies = order.seen.iter().filter(|one| one.squad == squad);
                let callings = bodies.map(|one| ours.get(one.body).ok().and_then(calling_of));
                (kind(callings), 0)
            }
            Over::Theirs(squad) => {
                let of_it = || {
                    foes.iter().filter(move |(_, soldier, _, health, _)| {
                        Some(soldier.side) != side && soldier.squad == squad && !health.is_dead()
                    })
                };
                let callings = of_it().map(|(.., npc)| npc.and_then(calling_of));
                (kind(callings), of_it().count())
            }
        };
        let calling = calling
            .and_then(rareicon_world::calling::of)
            .map(|calling| calling.name.as_str());
        told(&i18n, &order, over, calling, in_sight)
    });
    let said = said.filter(|said| !said.is_empty());
    let at = said.as_ref().and(at).map(|at| (at + FROM_CURSOR) / scale.0);
    if !super::badges::placed(&node, at) {
        set_shown(&mut node, at);
    }
    let said = said.unwrap_or_default();
    if text.0 != said {
        text.0 = said;
    }
}

pub(super) fn fold(tips: Query<Entity, With<Tip>>, mut commands: Commands) {
    for tip in &tips {
        commands.entity(tip).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mmorpg_net::dim2::{SquadRoll, WarTally};

    fn with_squad(doing: SquadDoing, broken: bool) -> Order {
        let mut order = super::super::tests::with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.generals[1].name = "Ada".to_string();
        roll.squads = vec![SquadRoll {
            squad: 2,
            at: Vec2::ZERO,
            standing: 3,
            stance: SquadStance::Defensive,
            broken,
            doing,
            road: Vec::new(),
        }];
        order.heard(roll);
        order.tally = Some(WarTally {
            side: 0,
            ours: 0,
            theirs: 0,
            won: None,
        });
        order
    }

    #[test]
    fn a_pinned_card_does_not_stand_over_the_map() {
        let pinned = Some((Over::Ours(2), Vec2::ONE));
        let mut map = WorldMap::default();
        assert_eq!(
            off_the_map(pinned, &map),
            (Some(Over::Ours(2)), Some(Vec2::ONE))
        );
        map.through = 0.1;
        assert_eq!(off_the_map(pinned, &map), (None, None));
    }

    #[test]
    fn our_outriders_card_says_they_ride_out() {
        let i18n = crate::i18n::english();
        let order = with_squad(SquadDoing::Stand, false);
        let rider = array::squads() - 1;
        let said = told(&i18n, &order, Over::Ours(rider), None, 0);
        assert_eq!(said, format!("Outriders {}", rider + 1));
    }

    #[test]
    fn our_squad_s_card_says_who_it_is_how_many_stand_and_what_it_is_about() {
        let i18n = crate::i18n::english();
        let order = with_squad(SquadDoing::Guard(1), false);
        let said = told(&i18n, &order, Over::Ours(2), Some("Scout"), 0);
        assert_eq!(
            said,
            "Squad 3 · Scout\n3 of 5 standing\nDefensive / Guarding Ada"
        );
        let order = with_squad(SquadDoing::March, true);
        let said = told(&i18n, &order, Over::Ours(2), None, 0);
        assert!(said.ends_with("Defensive / Running"), "{said}");
        let order = with_squad(SquadDoing::Attack(array::number_of(0)), false);
        let said = told(&i18n, &order, Over::Ours(2), None, 0);
        assert!(said.ends_with("Attacking an enemy general"), "{said}");
    }

    #[test]
    fn an_enemy_s_card_says_only_what_is_in_sight_of_it() {
        let i18n = crate::i18n::english();
        let order = with_squad(SquadDoing::Hold, false);
        let said = told(&i18n, &order, Over::Theirs(2), Some("Mage"), 4);
        assert_eq!(said, "Enemy squad 3 · Mage\n4 in sight");
        let general = told(&i18n, &order, Over::Theirs(array::number_of(1)), None, 1);
        assert_eq!(general, "An enemy general");
    }

    #[test]
    fn a_general_s_card_names_them_and_says_when_they_are_down() {
        let i18n = crate::i18n::english();
        let mut order = with_squad(SquadDoing::Stand, false);
        let said = told(&i18n, &order, Over::Ours(array::number_of(1)), None, 0);
        assert_eq!(said, "General Ada");
        let mut roll = order.roll.clone().unwrap();
        roll.generals[1].up = false;
        order.heard(roll);
        let said = told(&i18n, &order, Over::Ours(array::number_of(1)), None, 0);
        assert_eq!(said, "General Ada\nDown");
    }
}
