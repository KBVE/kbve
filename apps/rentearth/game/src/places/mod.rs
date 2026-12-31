//! Places built and kept: the city, its scene from Unreal, stairs, the kit put
//! down in play, props and what cannot be walked through.

pub mod baked;
pub mod cast;
pub mod circuit;
pub mod circuit_light;
pub mod city;
pub mod facade;
pub mod glow;
pub mod haze;
pub mod kit;
pub mod lamps;
pub mod lend;
pub mod mining;
pub mod night;
pub mod props;
pub mod scene;
pub mod signs;
pub mod solid;
pub mod stairs;
pub mod station;
pub mod traffic;
pub mod wreck;

use bevy::prelude::*;

pub struct PlacesPlugin;

impl Plugin for PlacesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            city::CityPlugin,
            stairs::StairsPlugin,
            kit::KitPlugin,
            mining::MiningPlugin,
            scene::ScenePlugin,
            station::StationPlugin,
        ))
        .add_plugins((
            night::NightPlugin,
            facade::FacadePlugin,
            glow::GlowPlugin,
            baked::BakedPlugin,
            lamps::LampsPlugin,
            cast::CastPlugin,
            circuit::CircuitPlugin,
            circuit_light::CircuitLightPlugin,
            haze::HazePlugin,
            signs::SignsPlugin,
            traffic::TrafficPlugin,
            wreck::WreckPlugin,
        ));
    }
}
