//! A market stall drawn on its own rather than baked into the ground, so it
//! opens and shuts: its counter laid while its keeper's hours are for work,
//! bare under a cloth otherwise, and bare all day at a pitch nobody keeps.

use crate::iso::Sprite;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::generated::{self, Generated};
use rareicon_world::settlement::{Prop, settlements};
use rareicon_world::villagers::{StallHours, stall_hours};

use crate::scenery::built::KitSprites;

pub struct StallPlugin;

impl Plugin for StallPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (raise_rows, raise_places, open_or_shut, clear));
    }
}

/// A stall, the town it stands in if that streams out, its keeper's hours
/// (none at a pitch nobody keeps), and whether it was last drawn open.
#[derive(Component)]
struct Stall {
    prop: Prop,
    town: Option<Entity>,
    hours: Option<StallHours>,
    open: Option<bool>,
}

/// Whether a laid piece is a stall, drawn here and not with the ground.
pub fn is_stall(name: &str) -> bool {
    name.starts_with("stall_") && !name.ends_with("_closed")
}

fn closed(piece: &str) -> String {
    format!("{piece}_closed")
}

fn raise(commands: &mut Commands, kit: &KitSprites, prop: &Prop, town: Option<Entity>) {
    let Some((sprite, anchor)) = kit.sprite(&prop.piece) else {
        return;
    };
    commands.spawn((
        Stall {
            prop: prop.clone(),
            town,
            hours: stall_hours(prop),
            open: None,
        },
        sprite,
        anchor,
        Transform::from_translation((prop.at * rareicon_world::TILE_SIZE as f32).extend(0.0)),
    ));
}

/// The rows' stalls, once the kit has loaded.
fn raise_rows(mut commands: Commands, kit: KitSprites, mut done: Local<bool>) {
    if *done || !kit.has("stall_s") {
        return;
    }
    *done = true;
    for prop in settlements()
        .iter()
        .flat_map(|settlement| settlement.props.iter())
        .filter(|prop| is_stall(&prop.piece))
    {
        raise(&mut commands, &kit, prop, None);
    }
}

/// A place's stalls as it streams in: held until the kit has loaded.
fn raise_places(
    mut commands: Commands,
    kit: KitSprites,
    towns: Query<(Entity, &Generated), Added<Generated>>,
    mut waiting: Local<Vec<(Entity, IVec2)>>,
) {
    waiting.extend(
        towns
            .iter()
            .map(|(town, generated)| (town, generated.region)),
    );
    if waiting.is_empty() || !kit.has("stall_s") {
        return;
    }
    // Peeked, never laid out here, and kept waiting until it is: laid out
    // on the frame, a place let go of stopped the game for seconds.
    waiting.retain(|(town, region)| {
        let Some(place) = generated::laid(*region) else {
            return true;
        };
        for prop in place.row.props.iter().filter(|prop| is_stall(&prop.piece)) {
            raise(&mut commands, &kit, prop, Some(*town));
        }
        false
    });
}

/// Each stall drawn open or shut as the hour has it.
fn open_or_shut(kit: KitSprites, mut stalls: Query<(&mut Stall, &mut Sprite, &mut Anchor)>) {
    let now = crate::iso::now();
    for (mut stall, mut sprite, mut anchor) in &mut stalls {
        let open = stall.hours.is_some_and(|hours| hours.open(now));
        if stall.open == Some(open) {
            continue;
        }
        let piece = match open {
            true => stall.prop.piece.clone(),
            false => closed(&stall.prop.piece),
        };
        let Some((drawn, stood)) = kit.sprite(&piece) else {
            continue;
        };
        stall.open = Some(open);
        *sprite = drawn;
        *anchor = stood;
    }
}

/// A stall goes with the place it stood in.
fn clear(
    mut commands: Commands,
    stalls: Query<(Entity, &Stall)>,
    towns: Query<(), With<Generated>>,
) {
    for (entity, stall) in &stalls {
        if stall.town.is_some_and(|town| !towns.contains(town)) {
            commands.entity(entity).despawn();
        }
    }
}
