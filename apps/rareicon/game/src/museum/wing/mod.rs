//! One module per wing, each owning its row of plinths.

use bevy::prelude::*;

pub mod attire;
pub mod beasts;
pub mod builds;
pub mod carts;
pub mod flora;
pub mod goods;
pub mod ground;
pub mod grove;
pub mod minions;
pub mod people;
pub mod relics;
pub mod spells;

pub struct WingsPlugin;

impl Plugin for WingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            people::PeoplePlugin,
            attire::AttirePlugin,
            beasts::BeastsPlugin,
            minions::MinionsPlugin,
            spells::SpellsPlugin,
            goods::GoodsPlugin,
            relics::RelicsPlugin,
            grove::GrovePlugin,
            flora::FloraPlugin,
            builds::BuildsPlugin,
            carts::CartsPlugin,
            ground::GroundPlugin,
        ));
    }
}
