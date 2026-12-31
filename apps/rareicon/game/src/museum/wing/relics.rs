//! Every relic, with where it is found and whose art its picture is.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use rareicon_world::items::{self, ItemKey};

use crate::front::Way;
use crate::i18n::keys::relic;
use crate::museum::{Exhibit, Hall, Note, Notes, Shown, Wing, open, plinth};
use crate::relics::Shipped;
use crate::ui::icons::{ITEM_ICON, Icons};

pub struct RelicsPlugin;

impl Plugin for RelicsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Way::Museum), raise)
            .add_systems(Update, hang.run_if(open));
    }
}

/// Not drawn yet: its picture waits on the atlas.
#[derive(Component)]
struct Unhung(ItemKey);

/// Stands where a relic's picture has not reached the atlas yet: its art is
/// painted apart from its row, and an empty plinth read as a relic missing.
const UNPAINTED: Color = Color::srgba(0.55, 0.5, 0.42, 0.6);

/// Every relic, in the registry's order.
fn relics() -> Vec<(Exhibit, Notes, ItemKey)> {
    crate::relics::all()
        .iter()
        .enumerate()
        .map(|(n, shipped)| {
            let row = items::get(shipped.key);
            let source = shipped
                .relic
                .credit
                .as_ref()
                .map(|credit| &credit.source_url);
            (
                Exhibit {
                    wing: Wing::Relics,
                    n,
                    name: row.name.clone(),
                    slug: row.r#ref.clone(),
                    sheet: row.img.clone().or(source.cloned()).unwrap_or_default(),
                },
                notes(shipped),
                shipped.key,
            )
        })
        .collect()
}

/// How it is found, then whose art it is in the bag's own words.
fn notes(shipped: &Shipped) -> Notes {
    let mut notes = vec![
        Note::Worded(shipped.relic.found_key.clone()),
        Note::Worded(relic::TOOLTIP_LABEL.to_string()),
        Note::Filled(
            relic::TOOLTIP_CREDIT.to_string(),
            vec![
                ("author", shipped.author.clone()),
                ("licence", shipped.licence.clone()),
            ],
        ),
    ];
    if !shipped.note.is_empty() {
        notes.push(Note::Said(shipped.note.clone()));
    }
    Notes(notes)
}

fn raise(mut commands: Commands) {
    for (exhibit, notes, key) in relics() {
        let at = plinth(exhibit.wing, exhibit.n);
        commands.spawn((
            exhibit,
            notes,
            Shown::still(),
            Hall,
            Unhung(key),
            Transform::from_translation(at.extend(crate::scenery::flora::sort_z_at(at.y))),
            Visibility::default(),
        ));
    }
}

fn hang(mut commands: Commands, icons: Icons, unhung: Query<(Entity, &Unhung)>) {
    if !icons.loaded() {
        return;
    }
    for (entity, Unhung(key)) in &unhung {
        let mut entity = commands.entity(entity);
        entity.remove::<Unhung>();
        let sprite = icons.sprite(*key, ITEM_ICON).unwrap_or_else(|| {
            crate::iso::Sprite::from_color(UNPAINTED, Vec2::splat(ITEM_ICON * 0.5))
        });
        entity.insert((sprite, Anchor::BOTTOM_CENTER));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_relic_has_a_plinth_saying_where_it_is_found_and_whose_it_is() {
        let i18n = crate::i18n::english();
        let relics = relics();
        assert!(!relics.is_empty());
        assert_eq!(relics.len(), crate::relics::all().len());
        for (n, (exhibit, Notes(notes), key)) in relics.iter().enumerate() {
            let shipped = &crate::relics::all()[n];
            assert_eq!(exhibit.n, n);
            assert_eq!(*key, shipped.key);
            assert_eq!(exhibit.name, items::get(*key).name);
            assert!(!exhibit.sheet.is_empty());
            let Note::Worded(found) = &notes[0] else {
                panic!("{}'s found line is not worded", exhibit.slug);
            };
            assert_ne!(i18n.get(found), found.as_str(), "{found} is unworded");
            let told = crate::museum::panel::noted(&i18n, &Notes(notes.clone()));
            assert!(told.contains(&shipped.author), "{told}");
            assert!(!told.contains("{{"), "{told}");
        }
    }

    #[test]
    fn the_relics_hang_beside_the_goods() {
        let goods = Wing::ALL.iter().position(|wing| *wing == Wing::Goods);
        let relics = Wing::ALL.iter().position(|wing| *wing == Wing::Relics);
        assert_eq!(relics, goods.map(|at| at + 1));
    }
}
