//! Zoomed out past the least whole stop a soldier is a few pixels, so each
//! squad and general is marked over the field as the minimap marks it.

use bevy::prelude::*;

use super::badges::placed;
use super::minimap::{Mark, dots, look, pieces};
use super::{Order, set_shown};
use crate::actor::camera::{MIN_ZOOM, PixelZoom};
use crate::ui::map::WorldMap;
use crate::ui::theme;

/// How many times its dot on the minimap a marker is.
const LARGER: f32 = 2.0;

#[derive(Component)]
pub(super) struct Marker(usize);

/// What is marked at `zoom`: nothing at a whole stop, where the soldiers read.
fn marked(order: &Order, zoom: &PixelZoom) -> Vec<Mark> {
    if zoom.drawn() >= MIN_ZOOM as f32 {
        return Vec::new();
    }
    // A squad's own bodies where it has any: the roll's point leads them.
    pieces(order, |squad| {
        let bodies = order.squads_at.get(&squad.squad);
        bodies.copied().unwrap_or(squad.at)
    })
}

/// Sizes `node` for `mark`, and says how big it is and its fill and rim.
fn dress(node: &mut Mut<Node>, mark: &Mark) -> (f32, Color, Color) {
    let (size, fill, rim, round) = look(mark.kind);
    let (size, round) = (size * LARGER, BorderRadius::all(Val::Px(round * LARGER)));
    if node.width != Val::Px(size) || node.border_radius != round {
        node.width = Val::Px(size);
        node.height = Val::Px(size);
        node.border_radius = round;
    }
    (size, fill, rim)
}

pub(super) fn show(
    order: Res<Order>,
    zoom: Res<PixelZoom>,
    map: Res<WorldMap>,
    scale: Res<UiScale>,
    mut markers: Query<(&Marker, &mut Node, &mut BackgroundColor, &mut BorderColor)>,
) {
    // The world map is turned and scaled its own way, and these stand over it.
    let marks = match map.shown() {
        true => Vec::new(),
        false => marked(&order, &zoom),
    };
    for (marker, mut node, mut back, mut edge) in &mut markers {
        let at = marks.get(marker.0).and_then(|mark| {
            let at = crate::iso::scene_to_window(crate::iso::on_the_ground(mark.at), 0.0)?;
            let (size, fill, rim) = dress(&mut node, mark);
            back.set_if_neq(BackgroundColor(fill));
            edge.set_if_neq(BorderColor::all(rim));
            Some(at / scale.0 - Vec2::splat(size / 2.0))
        });
        if !placed(&node, at) {
            set_shown(&mut node, at);
        }
    }
}

pub(super) fn raise(mut commands: Commands) {
    for nth in 0..dots() {
        commands.spawn((
            Marker(nth),
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::all(Val::Px(theme::EDGE)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::NONE),
            BorderColor::all(Color::NONE),
            GlobalZIndex(theme::MENU_LAYER - 3),
        ));
    }
}

pub(super) fn fold(markers: Query<Entity, With<Marker>>, mut commands: Commands) {
    for marker in &markers {
        commands.entity(marker).despawn();
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use mmorpg_net::dim2::{SquadDoing, SquadRoll, SquadStance};

    use super::super::minimap::{DOT, Kind};
    use super::super::tests::with_generals;
    use super::*;
    use crate::actor::camera::MAX_ZOOM;

    fn zoomed(level: u32, under: u8) -> PixelZoom {
        let mut zoom = PixelZoom::default();
        (zoom.level, zoom.under) = (level, under);
        zoom
    }

    /// One squad up, one all down, three generals and an enemy seen.
    fn at_war() -> Order {
        let mut order = with_generals();
        let mut roll = order.roll.clone().unwrap();
        roll.squads = [(0, 5), (1, 0)]
            .map(|(squad, standing)| SquadRoll {
                squad,
                at: roll.field,
                standing,
                stance: SquadStance::Defensive,
                broken: false,
                doing: SquadDoing::Stand,
                road: Vec::new(),
            })
            .to_vec();
        order.last_seen.insert(2, (roll.field, 0.0));
        order.heard(roll);
        order
    }

    #[test]
    fn a_squad_is_marked_below_the_least_stop_and_at_no_stop() {
        let order = at_war();
        for level in MIN_ZOOM..=MAX_ZOOM {
            let marks = marked(&order, &zoomed(level, 0));
            assert!(marks.is_empty(), "marked at {level}x");
        }
        for under in [1, 2] {
            let marks = marked(&order, &zoomed(MIN_ZOOM, under));
            assert_eq!(marks.len(), 5, "{marks:?}");
            let squads = marks
                .iter()
                .filter(|mark| matches!(mark.kind, Kind::Ours { .. }))
                .count();
            assert_eq!(squads, 1, "one a squad with anybody up");
        }
        assert!(marked(&Order::default(), &zoomed(MIN_ZOOM, 1)).is_empty());
    }

    #[test]
    fn a_squad_is_marked_where_its_bodies_are() {
        let mut order = at_war();
        let zoom = zoomed(MIN_ZOOM, 1);
        let field = order.roll.as_ref().unwrap().field;
        assert_eq!(marked(&order, &zoom)[0].at, field);
        let bodies = field + Vec2::X * 90.0;
        order.squads_at.insert(0, bodies);
        assert_eq!(marked(&order, &zoom)[0].at, bodies);
    }

    #[test]
    fn the_markers_come_up_over_their_squads_and_go_down_again() {
        let order = at_war();
        let field = order.roll.as_ref().unwrap().field;
        let middle = Vec2::new(640.0, 360.0);
        crate::iso::look_here(Some((crate::iso::on_the_ground(field), 0.5, middle)));
        let mut world = World::new();
        world.insert_resource(order);
        world.insert_resource(UiScale::default());
        world.init_resource::<WorldMap>();
        world.insert_resource(zoomed(MIN_ZOOM, 1));
        world.run_system_once(raise).unwrap();
        let up = |world: &mut World| -> Vec<(usize, Val, Val)> {
            let mut markers = world.query::<(&Marker, &Node)>();
            markers
                .iter(world)
                .filter(|(_, node)| node.display == Display::Flex)
                .map(|(marker, node)| (marker.0, node.left, node.top))
                .collect()
        };
        world.run_system_once(show).unwrap();
        let shown = up(&mut world);
        assert_eq!(shown.len(), 5, "{shown:?}");
        let corner = middle - Vec2::splat(DOT * LARGER / 2.0);
        assert!(
            shown.contains(&(0, Val::Px(corner.x), Val::Px(corner.y))),
            "{shown:?}"
        );
        for (through, count) in [(0.1, 0), (1.0, 0), (0.0, 5)] {
            world.resource_mut::<WorldMap>().through = through;
            world.run_system_once(show).unwrap();
            let shown = up(&mut world);
            assert_eq!(shown.len(), count, "the world map {through} up: {shown:?}");
        }
        world.insert_resource(zoomed(MIN_ZOOM, 0));
        world.run_system_once(show).unwrap();
        crate::iso::look_here(None);
        assert!(up(&mut world).is_empty(), "left up at the least stop");
    }
}
