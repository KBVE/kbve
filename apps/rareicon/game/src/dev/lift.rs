//! What the lift is doing at the moment of a shot, logged, off unless
//! `RAREICON_LIFT_PROBE` is set: each car's place on the timetable, each gate
//! rail's slide and whether it and its card are shown, and what the cutaway
//! cut and for whom. A shot says what was drawn; this says why.

use bevy::prelude::*;
use rareicon_world::structures::{self, CARS, Storey};

use crate::iso::{self, cards::Card};
use crate::scenery::built::CutFor;
use crate::scenery::lift::{Gate, Lift};

pub struct LiftProbePlugin;

impl Plugin for LiftProbePlugin {
    fn build(&self, app: &mut App) {
        if super::asked("lift_probe").is_none() {
            return;
        }
        app.init_resource::<CutFor>()
            .add_systems(PostUpdate, log.after(iso::Placing));
    }
}

#[allow(clippy::type_complexity)]
fn log(
    time: Res<Time>,
    mut done: Local<bool>,
    cut: Res<CutFor>,
    gates: Query<(Entity, &Gate, &Transform, &Visibility)>,
    cars: Query<(Entity, &Lift, &Transform)>,
    cards: Query<(&Card, &Transform, &Visibility)>,
    bodies: Query<(
        Entity,
        &Transform,
        Option<&Storey>,
        Has<crate::actor::player::Player>,
    )>,
) {
    if *done || time.elapsed_secs() < super::shot::settle() {
        return;
    }
    *done = true;
    let now = iso::now();
    info!("lift probe: elapsed {:.2}", now.elapsed);
    for which in 0..CARS {
        info!(
            "lift probe: car {which} {:?} floor {:.2} ground gate {:.2} top gate {:.2}",
            structures::car_of(now, which),
            structures::car_floor_of(now, which),
            structures::gate_open(now, which, false),
            structures::gate_open(now, which, true),
        );
    }
    let card_of = |of: Entity| {
        cards
            .iter()
            .find(|(card, ..)| card.of == of)
            .map(|(_, at, shown)| (at.translation, *shown))
    };
    for (entity, gate, at, shown) in &gates {
        let slid = structures::gate_open(now, gate.which, gate.top) * 2.0 * structures::CAR_HALF;
        info!(
            "lift probe: gate {entity} car {} top {} at {:.2} slid {:.2} placed {:?} {shown:?} card {:?}",
            gate.which,
            gate.top,
            gate.at,
            slid,
            at.translation.truncate(),
            card_of(entity),
        );
    }
    for (entity, lift, at) in &cars {
        info!(
            "lift probe: car piece {entity} of {} placed {:?} card {:?}",
            lift.0,
            at.translation.truncate(),
            card_of(entity),
        );
    }
    for (who, at, storey, building, near) in &cut.wanted {
        let body = bodies.get(*who).ok();
        info!(
            "lift probe: wanted cut of {building} at storey {storey} near {near:.2} for {who} at {at:?} (tiles {:?}) on {:?} player {} in a shaft {}",
            *at / rareicon_world::TILE_SIZE as f32,
            body.and_then(|(_, _, storey, _)| storey.copied()),
            body.is_some_and(|(.., player)| player),
            structures::shaft_floor(*at, now).is_some(),
        );
    }
    for (building, storey, fade, wanted) in &cut.cut {
        info!("lift probe: cut {building} storey {storey} fade {fade:.2} wanted {wanted}");
    }
}
