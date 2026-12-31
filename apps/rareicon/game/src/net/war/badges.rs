//! A group's number over each squad kept in it, so which key recalls what is
//! on the field and not only in the commander's head.

use bevy::prelude::*;
use bevy::text::FontSize;
use rareicon_world::array;

use super::{GROUP_KEYS, Order, set_shown};
use crate::ui::map::WorldMap;
use crate::ui::theme;

/// The number over one squad.
#[derive(Component)]
pub(super) struct Badge(u8);

/// Window pixels a badge stands in, and above its squad's heads.
const BADGE_WIDE: f32 = 16.0;
const BADGE_HIGH: f32 = 16.0;
const OVER_HEADS: f32 = 2.0;

/// The group `squad` is kept in, by the digit that recalls it: the first in
/// the keyboard's order, one to nine and then nought, where it is in more.
pub(super) fn group_of(groups: &[Vec<u8>; GROUP_KEYS.len()], squad: u8) -> Option<usize> {
    (1..GROUP_KEYS.len())
        .chain(std::iter::once(0))
        .find(|digit| groups[*digit].contains(&squad))
}

pub(super) fn raise(mut commands: Commands) {
    for squad in 0..array::squads() {
        commands.spawn((
            Badge(squad),
            Text::default(),
            TextFont {
                font_size: FontSize::Px(theme::SMALL_TEXT),
                ..default()
            },
            TextColor(theme::BRASS),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: theme::SHADOW,
            },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(BADGE_WIDE),
                height: Val::Px(BADGE_HIGH),
                display: Display::None,
                ..default()
            },
            GlobalZIndex(theme::MENU_LAYER - 2),
        ));
    }
}

/// Where `squad`'s badge goes in the window: centred over the tallest of its
/// bodies in view.
fn over(order: &Order, squad: u8) -> Option<Vec2> {
    let figures = order.seen.iter().filter(|one| one.squad == squad);
    let (sum, count, top) = figures.fold((0.0, 0.0, f32::INFINITY), |(sum, count, top), one| {
        (
            sum + one.figure.center().x,
            count + 1.0,
            top.min(one.figure.min.y),
        )
    });
    (count > 0.0).then(|| Vec2::new(sum / count, top))
}

/// Whether `node` already stands as `set_shown` would put it at `at`: asked
/// first, since a write through `Mut` is a change whether or not it differs.
pub(super) fn placed(node: &Node, at: Option<Vec2>) -> bool {
    match at {
        None => node.display == Display::None,
        Some(at) => {
            node.display == Display::Flex && node.left == Val::Px(at.x) && node.top == Val::Px(at.y)
        }
    }
}

pub(super) fn show(
    order: Res<Order>,
    scale: Res<UiScale>,
    map: Res<WorldMap>,
    mut badges: Query<(&Badge, &mut Node, &mut Text)>,
) {
    for (badge, mut node, mut text) in &mut badges {
        let group = group_of(&order.groups, badge.0);
        let at = group
            .filter(|_| !map.shown())
            .and(over(&order, badge.0))
            .map(|top| top / scale.0 - Vec2::new(BADGE_WIDE / 2.0, BADGE_HIGH + OVER_HEADS));
        if !placed(&node, at) {
            set_shown(&mut node, at);
        }
        let digit = group.map(|digit| digit.to_string()).unwrap_or_default();
        if text.0 != digit {
            text.0 = digit;
        }
    }
}

pub(super) fn fold(badges: Query<Entity, With<Badge>>, mut commands: Commands) {
    for badge in &badges {
        commands.entity(badge).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squad_wears_the_first_group_it_is_in_from_one_to_nought() {
        let mut groups: [Vec<u8>; GROUP_KEYS.len()] = Default::default();
        assert_eq!(group_of(&groups, 2), None);
        groups[0] = vec![2];
        assert_eq!(group_of(&groups, 2), Some(0));
        groups[7] = vec![2, 3];
        groups[3] = vec![2];
        assert_eq!(group_of(&groups, 2), Some(3));
        assert_eq!(group_of(&groups, 3), Some(7));
    }

    #[test]
    fn no_badge_stands_over_the_map() {
        let mut app = App::new();
        let mut order = Order::default();
        order.groups[3] = vec![2];
        order.seen = vec![super::super::Seen {
            body: app.world_mut().spawn_empty().id(),
            squad: 2,
            at: Vec2::ZERO,
            figure: Rect::from_center_size(Vec2::splat(100.0), Vec2::splat(10.0)),
        }];
        app.insert_resource(order)
            .init_resource::<UiScale>()
            .init_resource::<WorldMap>()
            .add_systems(Startup, raise)
            .add_systems(Update, show);
        let mut standing = |through: f32| {
            app.world_mut().resource_mut::<WorldMap>().through = through;
            app.update();
            let mut badges = app.world_mut().query::<(&Badge, &Node)>();
            badges
                .iter(app.world())
                .filter(|(_, node)| node.display != Display::None)
                .map(|(badge, _)| badge.0)
                .collect::<Vec<u8>>()
        };
        assert_eq!(standing(0.0), vec![2]);
        assert!(standing(0.1).is_empty(), "a badge over the map easing in");
        assert!(standing(1.0).is_empty(), "a badge over the map");
        assert_eq!(standing(0.0), vec![2], "gone for good");
    }
}
