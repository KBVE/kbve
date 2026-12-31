//! A vessel a player set down, drawn where the authority says it stands: a
//! kit piece of its own, as a stall is, since no row lays it. And, while one
//! is pointed at in the bag, its ghost where clicking it would set it down.

use crate::iso::Sprite;
use crate::ui::pointed::Pointed;
use bevy::prelude::*;
use rareicon_world::deed::Deed;
use rareicon_world::items::ItemKey;
use rareicon_world::structures::Storey;
use rareicon_world::vessel::{Laid, Vessel, may_set_down, set_down_as};

use crate::scenery::built::KitSprites;
use crate::ui::bag::BagCell;
use crate::ui::inventory::Carried;

pub struct LaidPlugin;

impl Plugin for LaidPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (draw, ghost));
    }
}

/// How far in front of the body a vessel clicked in the bag is set down, in
/// tiles.
const SET_DOWN_AHEAD: f32 = 1.5;

/// Where a body at `body` sets a vessel down.
pub(crate) fn spot(body: Vec2) -> Vec2 {
    body - Vec2::Y * SET_DOWN_AHEAD * rareicon_world::TILE_SIZE as f32
}

/// Each set down not drawn yet, once the kit has loaded.
fn draw(mut commands: Commands, kit: KitSprites, laid: Query<(Entity, &Laid), Without<Sprite>>) {
    for (entity, laid) in &laid {
        let Some((sprite, anchor)) = laid.piece().and_then(|piece| kit.sprite(piece)) else {
            continue;
        };
        commands.entity(entity).insert((
            sprite,
            anchor,
            Transform::from_translation(laid.vessel.middle().extend(0.0)),
            Visibility::default(),
        ));
    }
}

#[derive(Component)]
struct Ghost;

const FITS: Color = Color::srgba(1.0, 1.0, 1.0, 0.55);
const REFUSED: Color = Color::srgba(1.0, 0.35, 0.3, 0.6);

/// The ghost of the vessel pointed at in the bag: pale where the server would
/// take it, red where it would not, which is anywhere but the player's own
/// house. Asked again only when the spot moves to another tile, something
/// else is set down, or a house is bought.
#[allow(clippy::too_many_arguments)]
fn ghost(
    mut commands: Commands,
    kit: KitSprites,
    carried: Carried,
    bodies: Query<(&Transform, Option<&Storey>), Without<Ghost>>,
    cells: Query<(&Pointed, &BagCell)>,
    laid: Query<&Laid>,
    deeds: Query<&Deed>,
    me: Option<Res<crate::net::Me>>,
    added: (Query<(), Added<Laid>>, Query<(), Changed<Deed>>),
    mut ghosts: Query<(Entity, &mut Sprite, &mut Transform), With<Ghost>>,
    mut asked: Local<Option<(Vessel, ItemKey, bool)>>,
) {
    let pointed = carried.get().and_then(|bag| {
        let (_, cell) = cells
            .iter()
            .find(|(interaction, _)| **interaction != Pointed::None)?;
        let stack = (*bag.0.slots.get(cell.0)?)?;
        let key = rareicon_world::items::Stack::from(stack).item.key()?;
        set_down_as(key).map(|(piece, _)| (key, piece))
    });
    let body = carried.who().and_then(|who| bodies.get(who).ok());
    let (Some((key, piece)), Some((body, storey))) = (pointed, body) else {
        for (ghost, ..) in &ghosts {
            commands.entity(ghost).despawn();
        }
        *asked = None;
        return;
    };
    let from = body.translation.truncate();
    let at = spot(from);
    let storey = storey
        .copied()
        .unwrap_or_else(|| rareicon_world::structures::storey_at(from));
    let vessel = Vessel::at(at, storey);
    let fits = match *asked {
        Some((was, item, fits))
            if was == vessel && item == key && added.0.is_empty() && added.1.is_empty() =>
        {
            fits
        }
        _ => {
            let owner = me.as_ref().map_or(0, |me| me.0.player_id);
            let fits = may_set_down(at, storey, from, owner, deeds, laid);
            *asked = Some((vessel, key, fits));
            fits
        }
    };
    let color = if fits { FITS } else { REFUSED };
    let place = Transform::from_translation(vessel.middle().extend(0.0));
    if let Ok((_, mut sprite, mut transform)) = ghosts.single_mut() {
        sprite.color = color;
        transform.set_if_neq(place);
        return;
    }
    let Some((mut sprite, anchor)) = kit.sprite(piece) else {
        return;
    };
    sprite.color = color;
    commands.spawn((Ghost, sprite, anchor, place, Visibility::default()));
}
