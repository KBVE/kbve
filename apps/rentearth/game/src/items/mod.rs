//! Things owned and used: what each kind of item is, bags and stores, what is
//! worn, what lies loose, and the galley.

pub mod cooking;
pub mod gear;
pub mod inventory;
pub mod kinds;
pub mod loose;
pub mod meals;
pub mod storage;
pub mod tabletop;

use bevy::prelude::*;

pub struct ItemsPlugin;

impl Plugin for ItemsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            gear::GearPlugin,
            kinds::KindsPlugin,
            inventory::InventoryPlugin,
            storage::StoragePlugin,
            cooking::CookingPlugin,
            meals::MealsPlugin,
            loose::LoosePlugin,
            tabletop::TabletopPlugin,
        ));
    }
}
