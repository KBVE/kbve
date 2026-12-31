//! Fighting: a ship's guns, the rifle in hand, shields, and the rogue drones
//! that fight back.

pub mod hostile;
pub mod melee;
pub mod rifle;
pub mod shield;
pub mod weapons;

use bevy::prelude::*;

pub struct CombatPlugin;

impl Plugin for CombatPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            shield::ShieldPlugin,
            hostile::HostilePlugin,
            melee::MeleePlugin,
            weapons::WeaponsPlugin,
            rifle::RiflePlugin,
        ));
    }
}
