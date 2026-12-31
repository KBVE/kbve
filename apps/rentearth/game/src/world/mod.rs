//! The planet and everything natural on it: the ground, sea, sky, clouds and
//! wind, and the origin the world is drawn about.

pub mod afar;
pub mod anchor;
pub mod asteroids;
pub mod backdrop;
pub mod cloud_map;
pub mod cloud_pass;
#[cfg(test)]
mod cloud_shaders;
pub mod clouds;
pub mod grade;
pub mod kept;
pub mod map;
pub mod moon;
pub mod occlusion;
pub mod ocean;
pub mod planet;
pub mod relief;
pub mod sky;
pub mod solari;
pub mod space;
pub mod spin;
pub mod surface;
pub mod system_map;
pub mod terrain;
pub mod weathering;
pub mod wind;

use bevy::prelude::*;

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            planet::PlanetPlugin,
            anchor::AnchorPlugin,
            (
                space::SpacePlugin,
                spin::SpinPlugin,
                moon::MoonPlugin,
                afar::AfarPlugin,
            ),
            (backdrop::BackdropPlugin, asteroids::AsteroidsPlugin),
            map::MapPlugin,
            system_map::SystemMapPlugin,
            terrain::TerrainPlugin,
            (
                sky::SkyPlugin,
                grade::GradePlugin,
                occlusion::OcclusionPlugin,
                solari::SolariPlugin,
            ),
            clouds::CloudsPlugin,
            cloud_map::CloudMapPlugin,
            ocean::OceanPlugin,
            wind::WindPlugin,
            surface::SurfacePlugin,
            weathering::WeatheringPlugin,
            kept::KeptPlugin,
        ));
    }
}
