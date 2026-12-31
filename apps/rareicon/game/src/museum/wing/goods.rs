//! Every item's icon.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::items::{self, ItemKey};

use crate::front::Way;
use crate::museum::{Exhibit, Hall, Shown, Wing, open, plinth};
use crate::ui::icons::{ITEM_ICON, Icons};

pub struct GoodsPlugin;

impl Plugin for GoodsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Way::Museum), raise)
            .add_systems(Update, hang.run_if(open));
    }
}

/// Not drawn yet: its picture waits on the atlas.
#[derive(Component)]
struct Unhung(ItemKey);

/// Every row with a picture, in key order.
fn goods() -> Vec<(Exhibit, ItemKey)> {
    items::keys()
        .filter_map(|key| {
            let row = items::get(key);
            Some((key, row, row.img.clone()?))
        })
        .enumerate()
        .map(|(n, (key, row, img))| {
            (
                Exhibit {
                    wing: Wing::Goods,
                    n,
                    name: row.name.clone(),
                    slug: row.r#ref.clone(),
                    sheet: img,
                },
                key,
            )
        })
        .collect()
}

fn raise(mut commands: Commands) {
    for (exhibit, key) in goods() {
        let at = plinth(exhibit.wing, exhibit.n);
        commands.spawn((
            exhibit,
            Shown::still(),
            Hall,
            Unhung(key),
            Transform::from_translation(at.extend(crate::scenery::flora::sort_z_at(at.y))),
            Visibility::default(),
        ));
    }
}

/// A row the atlas has no cell for stays an empty plinth, as its bag square
/// shows nothing.
fn hang(mut commands: Commands, icons: Icons, unhung: Query<(Entity, &Unhung)>) {
    if !icons.loaded() {
        return;
    }
    for (entity, Unhung(key)) in &unhung {
        let mut entity = commands.entity(entity);
        entity.remove::<Unhung>();
        if let Some(sprite) = icons.sprite(*key, ITEM_ICON) {
            entity.insert((sprite, Anchor::BOTTOM_CENTER));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_with_a_picture_has_a_plinth() {
        let goods = goods();
        let pictured = items::keys()
            .filter(|key| items::get(*key).img.is_some())
            .count();
        assert!(pictured > 0);
        assert_eq!(goods.len(), pictured);
        for (n, (exhibit, key)) in goods.iter().enumerate() {
            assert_eq!(exhibit.n, n);
            assert_eq!(exhibit.slug, items::get(*key).r#ref);
        }
    }
}
