//! Everything drawn over the world: the screen kit, HUD, visor, holograms,
//! flight readout, menus, settings, the bag's screen, language and the story.

pub mod compass;
pub mod flight_hud;
pub mod holo;
pub mod hud;
pub mod inventory;
pub mod kit;
pub mod language;
pub mod menu;
pub mod options;
pub mod settings;
pub mod space_hud;
pub mod story;
pub mod tips;
pub mod visor;

pub use kit::*;

use bevy::app::{App, Plugin};

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            menu::MenuPlugin,
            options::OptionsPlugin,
            kit::KitPlugin,
            language::LanguagePlugin,
            story::StoryPlugin,
            inventory::InventoryUiPlugin,
            hud::HudPlugin,
            compass::CompassPlugin,
            holo::HoloPlugin,
            visor::VisorPlugin,
            flight_hud::FlightHudPlugin,
            space_hud::SpaceHudPlugin,
            tips::TipsPlugin,
        ));
    }
}
