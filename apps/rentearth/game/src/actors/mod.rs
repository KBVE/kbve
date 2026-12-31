//! Anything that walks or is posed: figures and their models, feet and vitals,
//! the crowd, beasts, crew, and the camera that follows them.

pub mod act;
pub mod beast;
pub mod boss;
pub mod camera;
pub mod crew;
pub mod dressed;
pub mod figure;
pub mod fill;
pub mod foot;
pub mod model;
pub mod people;
pub mod posts;
pub mod robot;
pub mod select;
pub mod sight;
pub mod vat;
pub mod vitals;

use bevy::prelude::*;

pub struct ActorsPlugin;

impl Plugin for ActorsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            camera::OrbitPlugin,
            figure::FigurePlugin,
            model::ModelsPlugin,
            vat::VatPlugin,
            beast::BeastsPlugin,
            boss::BossPlugin,
            foot::FootPlugin,
            people::PeoplePlugin,
            people::baked::BakedPlugin,
            (select::SelectPlugin, sight::SightPlugin),
            act::ActPlugin,
            (crew::CrewPlugin, robot::RobotPlugin),
            dressed::DressedPlugin,
            posts::PostsPlugin,
            fill::FillPlugin,
        ));
    }
}
