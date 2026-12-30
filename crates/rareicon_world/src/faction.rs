//! Who a settlement can be held by, and the colours each flies: the
//! `type: "faction"` rows of `docs/mapdb`, as both ends read them.

use crate::live::Made;
use crate::settlement::{RowId, registry};
use kbve_proto::kbve::common::v1::Color;

/// A faction's row.
#[derive(Debug, Clone, PartialEq)]
pub struct FactionRow {
    /// Its row.
    pub id: RowId,
    /// Its row's ref.
    pub slug: String,
    /// What it is called.
    pub name: String,
    /// The colours it flies.
    pub heraldry: Heraldry,
    /// The settlement it rules from, if one is named.
    pub capital: Option<RowId>,
    /// The factions it is at war with, as NPC rows name theirs.
    pub hostile: Vec<String>,
}

/// A banner's three colours, as the bytes the row wrote: its `primary`,
/// `secondary` and `tertiary`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Heraldry {
    /// The cloth.
    pub field: [u8; 3],
    /// What is borne on it.
    pub device: [u8; 3],
    /// Its edge and its tail.
    pub hem: [u8; 3],
}

static FACTIONS: Made<Vec<FactionRow>> = Made::new(|| {
    registry()
        .factions
        .iter()
        .map(|faction| {
            let banner = faction.banner.clone().unwrap_or_default();
            FactionRow {
                id: RowId::of(&faction.r#ref),
                slug: faction.r#ref.clone(),
                name: faction.name.clone(),
                heraldry: Heraldry {
                    field: bytes(banner.primary),
                    device: bytes(banner.secondary),
                    hem: bytes(banner.tertiary),
                },
                capital: faction.capital_settlement_ref.as_deref().map(RowId::of),
                hostile: faction.hostile_faction_refs.clone(),
            }
        })
        .collect()
});

/// Every faction there is.
pub fn factions() -> &'static [FactionRow] {
    &FACTIONS
}

/// The faction `id`, if there is one.
pub fn faction(id: RowId) -> Option<&'static FactionRow> {
    factions().iter().find(|faction| faction.id == id)
}

/// The bake refuses a banner short of a colour, so none is missing here.
fn bytes(colour: Option<Color>) -> [u8; 3] {
    let colour = colour.unwrap_or_default();
    [colour.r, colour.g, colour.b].map(|channel| (channel * 255.0).round() as u8)
}

/// The faction a town's row says holds it: nobody, for a place a game laid
/// out for itself.
pub fn held_by_its_row(town: crate::estate::Town) -> Option<RowId> {
    match town {
        crate::estate::Town::Row(id) => crate::settlement::settlements()
            .iter()
            .find(|row| row.id == id)
            .and_then(|row| row.held_by),
        crate::estate::Town::Region(_) => None,
    }
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use std::collections::HashMap;

    use bevy_app::{App, Plugin, Update};
    use bevy_ecs::prelude::*;

    use super::{faction, held_by_its_row};
    use crate::estate::Town;
    use crate::settlement::{RowId, Settlement};

    /// Who holds a settlement now, on its entity: its row's holder until the
    /// authority gives it to another.
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Held(pub Option<RowId>);

    /// A town the authority has given to another faction than its row's, on
    /// an entity of its own: what a server replicates and every end follows,
    /// so one joining late learns every town that has fallen. Its entity
    /// gone, the town is its row's holder's again.
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    #[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Fallen {
        /// The town.
        pub town: Town,
        /// The faction it fell to.
        pub to: RowId,
    }

    /// A town asked of the end that holds authority for a faction: the
    /// server, or a game alone.
    #[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Seize {
        /// The town.
        pub town: Town,
        /// The faction to hold it.
        pub by: RowId,
    }

    /// A seizure the authority would not make, and why.
    #[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct SeizeRefused {
        /// What was asked.
        pub seize: Seize,
        /// Why not.
        pub why: Unseizable,
    }

    /// Why a seizure was refused.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Unseizable {
        /// No faction row has that id.
        NoSuchFaction,
        /// No settlement row has that id.
        NoSuchTown,
    }

    impl Seize {
        /// `town:faction`, both by their rows' refs, as a dev asks for one.
        pub fn parse(said: &str) -> Result<Seize, String> {
            let (town, by) = said
                .split_once(':')
                .ok_or_else(|| format!("{said:?} is not town:faction"))?;
            Ok(Seize {
                town: Town::Row(RowId::of(town.trim())),
                by: RowId::of(by.trim()),
            })
        }
    }

    /// Where `Fallen` is followed into `Held`: what reads a holder goes after
    /// it.
    #[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Holding;

    /// Both ends follow who holds what. Only the authority adds [`seize`].
    pub struct HoldingPlugin;

    impl Plugin for HoldingPlugin {
        fn build(&self, app: &mut App) {
            app.add_message::<Seize>()
                .add_message::<SeizeRefused>()
                .add_systems(Update, follow_holders.in_set(Holding));
        }
    }

    /// The authority's half: each seizure checked and made a `Fallen`, or that
    /// one moved to its new holder, or undone where the town goes back to its
    /// row's. Runs before [`Holding`].
    pub fn seize(
        mut commands: Commands,
        mut asked: MessageReader<Seize>,
        mut made: Query<(Entity, &mut Fallen)>,
        mut refused: MessageWriter<SeizeRefused>,
    ) {
        for seize in asked.read().copied() {
            let why = if faction(seize.by).is_none() {
                Some(Unseizable::NoSuchFaction)
            } else if matches!(seize.town, Town::Row(id)
                if !crate::settlement::settlements().iter().any(|row| row.id == id))
            {
                Some(Unseizable::NoSuchTown)
            } else {
                None
            };
            if let Some(why) = why {
                refused.write(SeizeRefused { seize, why });
                continue;
            }
            let home = held_by_its_row(seize.town) == Some(seize.by);
            match made
                .iter_mut()
                .find(|(_, fallen)| fallen.town == seize.town)
            {
                Some((entity, _)) if home => commands.entity(entity).despawn(),
                Some((_, mut fallen)) => fallen.to = seize.by,
                None if home => {}
                None => {
                    commands.spawn(Fallen {
                        town: seize.town,
                        to: seize.by,
                    });
                }
            }
        }
    }

    /// Every settlement's [`Held`] as its row and the towns that fell say,
    /// written only where it changes: `Changed<Held>` is a town that fell.
    /// Asked of every town only on a frame something could have moved one --
    /// a town come, or a fall made, moved or undone -- not every frame of a
    /// world at peace.
    pub fn follow_holders(
        mut commands: Commands,
        fallen: Query<Ref<Fallen>>,
        mut undone: RemovedComponents<Fallen>,
        come: Query<(), Added<Settlement>>,
        mut towns: Query<(Entity, &Settlement, Option<&mut Held>)>,
    ) {
        let undone = undone.read().count() > 0;
        if !undone && come.is_empty() && !fallen.iter().any(|fallen| fallen.is_changed()) {
            return;
        }
        let fell: HashMap<Town, RowId> = fallen
            .iter()
            .map(|fallen| (fallen.town, fallen.to))
            .collect();
        for (entity, settlement, held) in &mut towns {
            let now = Held(
                fell.get(&settlement.town)
                    .copied()
                    .or_else(|| held_by_its_row(settlement.town)),
            );
            match held {
                Some(mut held) => {
                    held.set_if_neq(now);
                }
                None => {
                    commands.entity(entity).insert(now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::settlements;

    #[test]
    fn rareford_is_held_by_rareicon_and_is_its_capital() {
        let rareford = settlements()
            .iter()
            .find(|row| row.slug == "rareford")
            .expect("no Rareford");
        let held = faction(rareford.held_by.expect("Rareford is held by nobody"))
            .expect("Rareford's holder is no faction");
        assert_eq!(held.slug, "rareicon");
        assert_eq!(held.capital, Some(rareford.id));
    }

    /// Transcribed from the flag's own colours when they left code: the
    /// banner over Rareford is the one it flew before.
    #[test]
    fn rareicon_flies_the_banner_it_flew_before() {
        let realm = faction(RowId::of("rareicon")).expect("no Rareicon");
        assert_eq!(
            realm.heraldry,
            Heraldry {
                field: [89, 122, 180],
                device: [205, 174, 113],
                hem: [65, 78, 108],
            }
        );
    }

    #[test]
    fn every_held_settlement_is_held_by_a_faction_there_is() {
        for row in settlements() {
            if let Some(holder) = row.held_by {
                assert!(faction(holder).is_some(), "{} is held by nobody", row.slug);
            }
        }
    }

    #[cfg(feature = "bevy")]
    mod holding {
        use bevy_app::{App, Update};
        use bevy_ecs::prelude::*;

        use super::super::*;
        use crate::estate::Town;
        use crate::settlement::{RowId, Settlement, settlements};

        fn world() -> (App, Entity) {
            let mut app = App::new();
            app.add_plugins(HoldingPlugin)
                .add_systems(Update, seize.before(Holding));
            let row = settlements()
                .iter()
                .find(|row| row.slug == "rareford")
                .expect("no Rareford");
            let town = app
                .world_mut()
                .spawn(Settlement::of(row, Town::Row(row.id)))
                .id();
            (app, town)
        }

        fn held(app: &App, town: Entity) -> Option<RowId> {
            app.world().get::<Held>(town).expect("not held").0
        }

        fn fallen(app: &mut App) -> Vec<Fallen> {
            app.world_mut()
                .query::<&Fallen>()
                .iter(app.world())
                .copied()
                .collect()
        }

        #[test]
        fn a_town_is_held_as_its_row_says_until_it_falls() {
            let (mut app, town) = world();
            app.update();
            assert_eq!(held(&app, town), Some(RowId::of("rareicon")));
            let rival = RowId::of("a rival");
            app.world_mut().spawn(Fallen {
                town: Town::Row(RowId::of("rareford")),
                to: rival,
            });
            app.update();
            assert_eq!(held(&app, town), Some(rival));
            let records: Vec<Entity> = app
                .world_mut()
                .query_filtered::<Entity, With<Fallen>>()
                .iter(app.world())
                .collect();
            for record in records {
                app.world_mut().despawn(record);
            }
            app.update();
            assert_eq!(held(&app, town), Some(RowId::of("rareicon")));
        }

        #[test]
        fn a_fallen_town_that_falls_again_follows_its_newest_holder() {
            let (mut app, town) = world();
            app.update();
            let (first, second) = (RowId::of("a rival"), RowId::of("another"));
            let record = app
                .world_mut()
                .spawn(Fallen {
                    town: Town::Row(RowId::of("rareford")),
                    to: first,
                })
                .id();
            app.update();
            assert_eq!(held(&app, town), Some(first));
            app.update();
            assert_eq!(held(&app, town), Some(first), "a quiet frame moved it");
            app.world_mut()
                .get_mut::<Fallen>(record)
                .expect("no record")
                .to = second;
            app.update();
            assert_eq!(held(&app, town), Some(second));
        }

        #[test]
        fn a_town_seized_for_its_own_holder_needs_no_record() {
            let (mut app, _) = world();
            app.world_mut().write_message(Seize {
                town: Town::Row(RowId::of("rareford")),
                by: RowId::of("rareicon"),
            });
            app.update();
            assert!(fallen(&mut app).is_empty());
        }

        #[test]
        fn a_seizure_for_no_faction_or_of_no_town_is_refused() {
            let (mut app, town) = world();
            app.world_mut().write_message(Seize {
                town: Town::Row(RowId::of("rareford")),
                by: RowId::of("nobody"),
            });
            app.world_mut().write_message(Seize {
                town: Town::Row(RowId::of("nowhere")),
                by: RowId::of("rareicon"),
            });
            app.update();
            assert!(fallen(&mut app).is_empty());
            assert_eq!(held(&app, town), Some(RowId::of("rareicon")));
            let refused: Vec<Unseizable> = app
                .world_mut()
                .resource_mut::<Messages<SeizeRefused>>()
                .drain()
                .map(|refused| refused.why)
                .collect();
            assert_eq!(refused, [Unseizable::NoSuchFaction, Unseizable::NoSuchTown]);
        }
    }
}
