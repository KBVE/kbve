//! Tools for making and checking the game: frame costs, screenshots, framed
//! views for the site, the animation museum and its flows.

pub mod costs;
mod door;
#[cfg(feature = "drive")]
pub mod drive;
pub mod flows;
pub mod media;
pub mod museum;
#[cfg(feature = "drive")]
pub mod record;
pub mod shot;
pub mod views;

use bevy::prelude::*;

#[cfg(all(feature = "drive", not(debug_assertions)))]
compile_error!("`drive` lets anything on this machine play the game: never in a release build");

pub struct ToolsPlugin;

impl Plugin for ToolsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            museum::MuseumPlugin,
            costs::CostsPlugin,
            shot::ShotPlugin,
            views::ViewsPlugin,
        ));
        #[cfg(feature = "drive")]
        app.add_plugins((drive::DrivePlugin, record::RecordPlugin));
    }
}
