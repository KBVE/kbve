//! What `dev::playthrough` reads of the war it plays, in window points.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use mmorpg_net::dim2::Shape;
use rareicon_world::array;

use super::{FORMATION, Order, loading, minimap, panel};

pub(crate) struct Glimpse {
    /// The loading screen is down.
    pub lifted: bool,
    pub chosen: Vec<u8>,
    pub ours: usize,
    /// A road is laid for some squad of ours.
    pub marching: bool,
    pub shape: Shape,
    /// Where each soldier of ours outside a general's guard is drawn.
    pub soldiers: Vec<Vec2>,
    pub formation: Option<Vec2>,
    pub asks: Option<Vec2>,
    pub help_shown: bool,
    pub minimap_hidden: bool,
}

pub(crate) fn glimpse(world: &mut World) -> Option<Glimpse> {
    let scale = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .single(world)
        .ok()?
        .scale_factor();
    let lifted = world.contains_resource::<loading::Readying>()
        && world
            .query_filtered::<(), With<loading::Loading>>()
            .iter(world)
            .next()
            .is_none();
    let middle = |node: &ComputedNode, at: &UiGlobalTransform| {
        (node.size().x > 0.0).then(|| at.translation / scale)
    };
    let formation = world
        .query::<(&panel::Presses, &ComputedNode, &UiGlobalTransform)>()
        .iter(world)
        .find(|(presses, ..)| presses.0 == FORMATION)
        .and_then(|(_, node, at)| middle(node, at));
    let asks = world
        .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<panel::Asks>>()
        .iter(world)
        .find_map(|(node, at)| middle(node, at));
    let help_shown = world
        .query_filtered::<&Node, With<panel::Help>>()
        .iter(world)
        .any(|node| node.display != Display::None);
    let minimap_hidden = world.resource::<minimap::Minimap>().hidden;
    let order = world.resource::<Order>();
    Some(Glimpse {
        lifted,
        chosen: order.chosen.clone(),
        ours: order.ours.len(),
        marching: !order.roads.is_empty(),
        shape: order.shape,
        soldiers: order
            .seen
            .iter()
            .filter(|one| array::general_numbered(one.squad).is_none())
            .map(|one| one.figure.center())
            .collect(),
        formation,
        asks,
        help_shown,
        minimap_hidden,
    })
}
