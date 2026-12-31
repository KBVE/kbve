//! Things flown or sat in: the fighter, the starship and its launch, landing,
//! jets, seats, turrets, its switches and parts, and the companion drone.

pub mod aboard;
pub mod air;
pub mod canopy;
pub mod drone;
pub mod entry;
pub mod explosion;
pub mod feel;
pub mod jets;
pub mod landing;
pub mod launch;
pub mod scanner;
pub mod scanner_rules;
pub mod seat;
pub mod ship;
pub mod starship;
pub mod starship_fx;
pub mod state;
pub mod turret;

use bevy::prelude::*;

use crate::actors::people::Player;
use crate::base::{Mode, Phase};

pub struct CraftPlugin;

impl Plugin for CraftPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ship::ShipPlugin,
            jets::JetsPlugin,
            drone::DronePlugin,
            starship::StarshipPlugin,
            seat::SeatPlugin,
            launch::LaunchPlugin,
            landing::LandingPlugin,
            starship_fx::StarshipFxPlugin,
            turret::TurretPlugin,
            state::StatePlugin,
            aboard::AboardPlugin,
            canopy::CanopyPlugin,
            entry::EntryPlugin,
            scanner::ScannerPlugin,
        ))
        .add_plugins((explosion::ExplosionPlugin, feel::FeelPlugin, air::AirPlugin))
        .add_systems(Update, mode.in_set(Phase::React));
    }
}

/// What the player does in play, read from what they sit in.
fn mode(
    player: Query<(Has<seat::Sitting>, Has<ship::Aboard>), With<Player>>,
    space: Option<Res<crate::world::space::Space>>,
    now: Option<Res<State<Mode>>>,
    mut next: Option<ResMut<NextState<Mode>>>,
) {
    let (Some(now), Some(next), Ok((sitting, aboard))) = (now, next.as_mut(), player.single())
    else {
        return;
    };
    let out = space.is_some_and(|s| s.at.is_some());
    let mode = match (aboard, sitting) {
        (true, _) if out => Mode::Space,
        (true, _) => Mode::Piloting,
        (false, true) => Mode::Seated,
        (false, false) => Mode::OnFoot,
    };
    if *now.get() != mode {
        next.set(mode);
    }
}
