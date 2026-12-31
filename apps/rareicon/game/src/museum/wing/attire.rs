//! Every shirt and jacket, worn.

use bevy::prelude::*;

use crate::actor::attire::{Garb, Holds, RACKS, Slot};
use crate::actor::memao::{self, Doing, Look};
use crate::front::Way;
use crate::museum::{Exhibit, Wing};

use super::people::{figure, stock_kit};

pub struct AttirePlugin;

impl Plugin for AttirePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Way::Museum), raise);
    }
}

/// One garment from every cut of the shirt and jacket racks, as the rack names it.
fn garments() -> Vec<(Exhibit, Garb)> {
    let mut garments = Vec::new();
    for rack in RACKS
        .iter()
        .filter(|rack| matches!(rack.slot, Slot::Shirt | Slot::Jacket))
    {
        let Holds::Suit(under, _, cuts) = &rack.holds else {
            continue;
        };
        for (at, cut) in cuts.iter().enumerate() {
            let garb = Garb::new(rack.slot, at as u16 + 1, 0);
            garments.push((
                Exhibit {
                    wing: Wing::Attire,
                    n: garments.len(),
                    name: garb.name(),
                    slug: format!("{}-{}", rack.called.to_lowercase(), garb.pick),
                    sheet: memao::sheet_path(rack.set, under, cut.body),
                },
                garb,
            ));
        }
    }
    garments
}

/// The player's outfit with the garment swapped in; a shirt is shown with no
/// jacket over it.
fn kit_with(garb: Garb) -> Vec<Garb> {
    let mut kit: Vec<Garb> = stock_kit()
        .into_iter()
        .filter(|worn| {
            worn.slot != garb.slot && !(garb.slot == Slot::Shirt && worn.slot == Slot::Jacket)
        })
        .collect();
    kit.push(garb);
    kit
}

fn raise(mut commands: Commands) {
    for (exhibit, garb) in garments() {
        commands.spawn(figure(exhibit, Look::nth(0), kit_with(garb), Doing::Walk));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::attire::{JACKETS, SHIRTS};

    #[test]
    fn every_shirt_and_jacket_has_a_plinth() {
        let garments = garments();
        assert_eq!(garments.len(), SHIRTS.len() + JACKETS.len());
        for (n, (exhibit, garb)) in garments.iter().enumerate() {
            assert_eq!(exhibit.n, n);
            let cuts: &[_] = match garb.slot {
                Slot::Shirt => &SHIRTS,
                _ => &JACKETS,
            };
            assert_eq!(exhibit.name, cuts[garb.pick as usize - 1].called);
        }
    }

    #[test]
    fn a_garment_is_worn_alone_in_its_slot() {
        for (_, garb) in garments() {
            let kit = kit_with(garb);
            assert_eq!(kit.iter().filter(|worn| worn.slot == garb.slot).count(), 1);
            assert!(kit.contains(&garb));
        }
    }
}
