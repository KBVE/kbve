//! Where the view, the ship under the player and the player are drawn, each
//! frame they are aboard, off unless `RAREICON_RIDE_LOG` names a file: one
//! line a frame of the frame's length and the three places in canvas pixels,
//! the ship and the player as they stand in the view. Played with the
//! server's `RAREICON_RIDE`, which puts the player aboard unattended.

use std::io::Write;

use bevy::prelude::*;
use rareicon_world::structures::Storey;
use rareicon_world::transport::vehicle::Run;

use crate::iso::{self, IsoCamera, cards::Card};

pub struct RidePlugin;

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        let Some(path) = super::asked("ride_log") else {
            return;
        };
        let Ok(file) = std::fs::File::create(&path) else {
            warn!("RAREICON_RIDE_LOG: cannot write {path}");
            return;
        };
        app.insert_resource(Log(file))
            .add_systems(PostUpdate, trace.after(iso::Placing));
    }
}

#[derive(Resource)]
struct Log(std::fs::File);

fn trace(
    time: Res<Time<Real>>,
    mut log: ResMut<Log>,
    camera: Query<&Transform, With<IsoCamera>>,
    player: Query<(Entity, Option<&Storey>), With<crate::actor::player::Player>>,
    ships: Query<(), With<Run>>,
    parents: Query<&ChildOf>,
    cards: Query<(&Card, &Transform)>,
) {
    let (Ok(camera), Ok((player, storey))) = (camera.single(), player.single()) else {
        return;
    };
    if storey != Some(&Storey::ABOARD) {
        return;
    }
    let (right, up) = (iso::view() * Vec3::X, iso::view() * Vec3::Y);
    let k = iso::K * iso::fine();
    let px = |at: Vec3| Vec2::new(at.dot(right), at.dot(up)) * k;
    let view = px(camera.translation);
    let Some(me) = cards
        .iter()
        .find(|(card, _)| {
            card.of == player || parents.iter_ancestors(card.of).any(|up| up == player)
        })
        .map(|(_, at)| px(at.translation))
    else {
        return;
    };
    let Some(ship) = cards
        .iter()
        .filter(|(card, _)| ships.contains(card.of))
        .map(|(_, at)| px(at.translation))
        .min_by(|a, b| a.distance_squared(me).total_cmp(&b.distance_squared(me)))
    else {
        return;
    };
    let (ship, me) = (ship - view, me - view);
    let _ = writeln!(
        log.0,
        "{:.4} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
        time.elapsed_secs_f64(),
        time.delta_secs() * 1000.0,
        view.x,
        view.y,
        ship.x,
        ship.y,
        me.x,
        me.y,
    );
}
