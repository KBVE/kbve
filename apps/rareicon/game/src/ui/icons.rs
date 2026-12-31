//! Each item's own picture, from the `docs/itemdb` row's `img`, packed into
//! one atlas by `tools/pack_icons.py`: what a bag's square shows of a thing
//! with a picture, drawn at half its size so every pixel stays square.

use crate::iso::Sprite;
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::ecs::system::SystemParam;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rareicon_world::items::ItemKey;
use serde::Deserialize;

/// A square's picture, a whole fraction of the art's 64 pixels.
pub const ITEM_ICON: f32 = 32.0;

/// Where each row's picture lies in the atlas, by its ref.
#[derive(Asset, TypePath, Deserialize)]
pub struct IconIndex {
    cell: u32,
    icons: HashMap<String, [u32; 2]>,
}

#[derive(Default, TypePath)]
struct IconLoader;

impl AssetLoader for IconLoader {
    type Asset = IconIndex;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _: &(),
        _: &mut LoadContext<'_>,
    ) -> Result<IconIndex, std::io::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        serde_json::from_slice(&bytes).map_err(std::io::Error::other)
    }

    fn extensions(&self) -> &[&str] {
        &["icons"]
    }
}

#[derive(Resource)]
struct ItemIcons {
    atlas: Handle<Image>,
    index: Handle<IconIndex>,
}

pub struct IconsPlugin;

impl Plugin for IconsPlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<IconIndex>()
            .init_asset_loader::<IconLoader>()
            .add_systems(Startup, load);
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(ItemIcons {
        atlas: assets.load("items/icons.png"),
        index: assets.load("items/icons.icons"),
    });
}

/// The atlas, for a square to be drawn from.
#[derive(SystemParam)]
pub struct Icons<'w> {
    icons: Option<Res<'w, ItemIcons>>,
    indexes: Res<'w, Assets<IconIndex>>,
}

impl Icons<'_> {
    /// `key`'s cell of the atlas, if its row has a picture and the atlas has
    /// loaded.
    fn cell(&self, key: ItemKey) -> Option<(Handle<Image>, Rect)> {
        let icons = self.icons.as_ref()?;
        let index = self.indexes.get(&icons.index)?;
        let [x, y] = *index.icons.get(&rareicon_world::items::get(key).r#ref)?;
        let cell = index.cell as f32;
        let (x, y) = (x as f32, y as f32);
        Some((icons.atlas.clone(), Rect::new(x, y, x + cell, y + cell)))
    }

    /// Whether a row missing from the atlas has no picture rather than one
    /// still on its way.
    pub fn loaded(&self) -> bool {
        self.icons
            .as_ref()
            .is_some_and(|icons| self.indexes.contains(&icons.index))
    }

    /// `key`'s picture drawn in the world, `size` world pixels across.
    pub fn sprite(&self, key: ItemKey, size: f32) -> Option<Sprite> {
        let (image, rect) = self.cell(key)?;
        Some(Sprite {
            image,
            rect: Some(rect),
            custom_size: Some(Vec2::splat(size)),
            ..default()
        })
    }

    /// `key`'s picture, if its row has one and the atlas has loaded.
    pub fn of(&self, key: ItemKey) -> Option<impl Bundle> {
        let icons = self.icons.as_ref()?;
        let index = self.indexes.get(&icons.index)?;
        let [x, y] = *index.icons.get(&rareicon_world::items::get(key).r#ref)?;
        let cell = index.cell as f32;
        Some((
            ImageNode {
                image: icons.atlas.clone(),
                rect: Some(Rect::new(
                    x as f32,
                    y as f32,
                    x as f32 + cell,
                    y as f32 + cell,
                )),
                ..default()
            },
            Node {
                width: Val::Px(ITEM_ICON),
                height: Val::Px(ITEM_ICON),
                ..default()
            },
            Pickable::IGNORE,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A row with a picture is drawn from its cell of the atlas; a row with
    /// none, or before the index has loaded, from nothing.
    #[test]
    fn a_row_with_a_picture_is_drawn_from_its_cell() {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<Image>()
            .init_asset::<IconIndex>();
        let coin = rareicon_world::items::item::COIN;
        let index = app
            .world_mut()
            .resource_mut::<Assets<IconIndex>>()
            .add(IconIndex {
                cell: 64,
                icons: HashMap::from([(rareicon_world::items::get(coin).r#ref.clone(), [128, 64])]),
            });
        let found = |app: &mut App, key: ItemKey| {
            app.world_mut()
                .run_system_once(move |icons: Icons| icons.of(key).is_some())
                .unwrap()
        };
        assert!(
            !found(&mut app, coin),
            "drawn before the atlas was asked for"
        );
        app.insert_resource(ItemIcons {
            atlas: Handle::default(),
            index,
        });
        assert!(found(&mut app, coin));
        assert!(!found(&mut app, rareicon_world::items::DRINKS[0]));
    }
}
