//! A farm and the fields it works: a garden ground whose row names a
//! farmhouse lot of its settlement (`farm: '<lot id>'`) is that farm's
//! field. See `docs/plans/rareicon-farming`.

use crate::settlement::{Ground, Lay, standing};
use crate::structures::House;

/// The fields the farm standing as `house` works: the gardens of its place
/// whose row names its lot, a laid settlement's or a generated place's.
pub fn fields_of(house: &House) -> Vec<Ground> {
    of_farm(house, |grounds, lot| {
        grounds
            .iter()
            .filter(|ground| is_field(ground, lot))
            .cloned()
            .collect()
    })
    .unwrap_or_default()
}

/// Whether the farm standing as `house` works any field: [`fields_of`]
/// asked without a copy of them.
pub fn farms(house: &House) -> bool {
    of_farm(house, |grounds, lot| {
        grounds.iter().any(|ground| is_field(ground, lot))
    })
    .unwrap_or(false)
}

fn is_field(ground: &Ground, lot: &str) -> bool {
    ground.kind == Lay::Garden && ground.farm.as_deref() == Some(lot)
}

/// `then` of the grounds of `house`'s place and its lot's id.
fn of_farm<T>(house: &House, then: impl FnOnce(&[Ground], &str) -> T) -> Option<T> {
    if house.id < crate::generated::FIRST_HOUSE {
        let here = standing().find(|standing| standing.house == house.id)?;
        return Some(then(&here.settlement.grounds, &here.lot.id));
    }
    let tile = (house.origin() / crate::TILE_SIZE as f32)
        .floor()
        .as_ivec2();
    let mut then = Some(then);
    crate::generated::find(tile, |place| {
        let raised = place
            .houses
            .iter()
            .find(|raised| raised.house.id == house.id)?;
        let lot = place.row.lots.get(usize::from(raised.key.lot))?;
        Some(then.take()?(&place.row.grounds, &lot.id))
    })
}

/// The crops the farm standing as `house` sows, by its farmer's row, in
/// the order its fields take them.
pub fn crops_of(house: &House) -> Vec<&'static crate::crop::Crop> {
    let farmer = |villager: &crate::villagers::Villager| villager.works_in == Some(house.id);
    let npc = if house.id < crate::generated::FIRST_HOUSE {
        crate::villagers::villagers()
            .iter()
            .find(|v| farmer(v))
            .map(|v| v.npc)
    } else {
        let tile = (house.origin() / crate::TILE_SIZE as f32)
            .floor()
            .as_ivec2();
        crate::generated::find(tile, |place| {
            crate::villagers::residents_of(place)
                .iter()
                .find(|v| farmer(v))
                .map(|v| v.npc)
        })
    };
    npc.map_or_else(Vec::new, |npc| {
        crate::villagers::grows(npc)
            .iter()
            .filter_map(|plant| crate::crop::of(*plant))
            .collect()
    })
}

#[cfg(feature = "bevy")]
pub use ecs::*;

#[cfg(feature = "bevy")]
mod ecs {
    use bevy_ecs::prelude::*;
    use bevy_math::IVec2;

    use crate::clock::WorldTime;
    use crate::crop::{Crop, Growth};
    use crate::items::ItemKey;
    use crate::settlement::{Ground, Lay};
    use crate::structures::House;

    /// A farm's field, on its own entity while its settlement stands, on
    /// every end: it is the rows, which every end holds.
    #[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Field {
        /// The farmhouse that works it, by its house number.
        pub farm: u16,
        /// Its south-west tile.
        pub low: IVec2,
        /// Tiles across and deep.
        pub size: IVec2,
        /// Which of its farm's fields, in row order: what turns its crop
        /// from year to year.
        pub nth: u16,
    }

    impl Field {
        /// How many tiles it is.
        pub fn tiles(&self) -> u32 {
            (self.size.x.max(0) * self.size.y.max(0)) as u32
        }

        /// Whether `tile` is one of its.
        pub fn holds(&self, tile: IVec2) -> bool {
            let off = tile - self.low;
            off.cmpge(IVec2::ZERO).all() && off.cmplt(self.size).all()
        }

        /// The tile of it nearest `tile`.
        pub fn nearest(&self, tile: IVec2) -> IVec2 {
            tile.clamp(self.low, self.low + self.size - IVec2::ONE)
        }

        /// The farmhouse that works it, laid or generated.
        pub fn farmhouse(&self) -> Option<House> {
            let tile = crate::TILE_SIZE as f32;
            crate::structures::houses()
                .find(|house| house.id == self.farm)
                .or_else(|| crate::structures::house_at(self.low.as_vec2() * tile))
                .filter(|house| house.id == self.farm)
        }

        /// Its tiles in the order a farmer works them: row by row, each the
        /// other way from the last.
        pub fn rows(&self) -> Vec<IVec2> {
            (0..self.size.y)
                .flat_map(|y| {
                    let across: Vec<i32> = match y % 2 {
                        0 => (0..self.size.x).collect(),
                        _ => (0..self.size.x).rev().collect(),
                    };
                    across.into_iter().map(move |x| self.low + IVec2::new(x, y))
                })
                .collect()
        }
    }

    /// The settlement a field lies in.
    #[derive(Component, Debug, PartialEq, Eq)]
    #[relationship(relationship_target = Fields)]
    pub struct FieldOf(pub Entity);

    /// The fields of a settlement, which go with it.
    #[derive(Component, Debug, Default, PartialEq, Eq)]
    #[relationship_target(relationship = FieldOf, linked_spawn)]
    pub struct Fields(Vec<Entity>);

    /// What a field was last sown with: on an entity of its own, made by the
    /// authority, keyed by the field's south-west tile.
    #[derive(Component, Debug, Clone, Copy, PartialEq)]
    #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
    pub struct Sown {
        /// The field, by its south-west tile.
        pub field: IVec2,
        /// The crop, by its plant's row.
        pub plant: ItemKey,
        /// When.
        pub at: WorldTime,
        /// How many of its tiles: as many as there was seed for.
        pub tiles: u32,
        /// Of its harvest, how much is still to be brought in once ripe.
        pub left: u32,
        /// Whether it has been reaped: stubble until it is sown again.
        pub reaped: bool,
    }

    impl Sown {
        /// Reaping begun on it, if it had not been.
        pub fn begin_reaping(&mut self) {
            if self.left == 0 && !self.reaped {
                self.left = self.tiles;
            }
        }

        /// One more of its tiles brought in, reaping being under way.
        pub fn one_reaped(&mut self) {
            self.left -= 1;
            self.reaped = self.left == 0;
        }

        /// How many of its tiles have been brought in, first in row order.
        pub fn reaped_tiles(&self) -> u32 {
            match (self.reaped, self.left) {
                (true, _) => self.tiles,
                (false, 0) => 0,
                (false, left) => self.tiles.saturating_sub(left),
            }
        }
    }

    /// What a field wants doing at a moment, as its last sowing has it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Wants {
        /// Left alone.
        Nothing,
        /// Sowing.
        Sow {
            /// Of its tiles, how many are sown so far.
            done: u32,
        },
        /// Reaping.
        Reap {
            /// Of its sown tiles, how many are brought in so far.
            done: u32,
        },
    }

    /// What `field` of `farm`, last sown as `sown`, wants doing at `now`:
    /// asked alike of a farmer and of a player's hand.
    pub fn wants(farm: &House, field: &Field, sown: Option<&Sown>, now: WorldTime) -> Wants {
        let crop = |plant| crate::crop::of(plant);
        match sown {
            Some(sowing) if !sowing.reaped => {
                let Some(crop) = crop(sowing.plant) else {
                    return Wants::Nothing;
                };
                match crop.growth(sowing.at, now) {
                    Growth::Ripe => Wants::Reap {
                        // Not begun while nothing is owed; else what is left.
                        done: match sowing.left {
                            0 => 0,
                            left => sowing.tiles.saturating_sub(left),
                        },
                    },
                    // Still being sown while its season lasts and the field has
                    // room: a farmer called away comes back to finish it.
                    Growth::Growing(_)
                        if sowing.at.year() == now.year()
                            && crop.may_sow(now)
                            && sowing.tiles < field.tiles() =>
                    {
                        Wants::Sow { done: sowing.tiles }
                    }
                    Growth::Growing(_) => Wants::Nothing,
                }
            }
            Some(sowing) if sowing.at.year() == now.year() => Wants::Nothing,
            _ => match this_years(farm, field, now) {
                Some(crop) if crop.may_sow(now) => Wants::Sow { done: 0 },
                _ => Wants::Nothing,
            },
        }
    }

    /// The crop `farm`'s farmer grows in `field` in the year `now` falls in.
    pub fn this_years(farm: &House, field: &Field, now: WorldTime) -> Option<&'static Crop> {
        let crops = super::crops_of(farm);
        (!crops.is_empty())
            .then(|| crops[(usize::from(field.nth) + now.year() as usize) % crops.len()])
    }

    /// What `field` is sown with next at `now`, and whether that starts a
    /// sowing afresh rather than going on with `sown`.
    pub fn to_sow(
        farm: &House,
        field: &Field,
        sown: Option<&Sown>,
        now: WorldTime,
    ) -> Option<(&'static Crop, bool)> {
        let going = sown.filter(|sowing| !sowing.reaped && sowing.at.year() == now.year());
        let crop = match going {
            Some(sowing) => crate::crop::of(sowing.plant),
            None => this_years(farm, field, now),
        }?;
        Some((crop, going.is_none()))
    }

    /// The kit piece a tile nothing is sown in is drawn as: ploughed and
    /// bare.
    pub const FALLOW: &str = "crop_fallow";

    /// How a field looks at a moment: what its sown tiles are drawn as, what
    /// its reaped ones are, and how far along its rows each runs. Equal from
    /// one moment to the next until a stage moves or a tile is worked, which
    /// is when it is drawn again.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Look {
        /// The piece a sown tile is drawn as.
        pub growing: Option<&'static str>,
        /// The piece a reaped tile is drawn as.
        pub stubble: Option<&'static str>,
        /// Tiles sown, first in row order.
        pub sown: u32,
        /// Of them, tiles reaped.
        pub reaped: u32,
    }

    impl Look {
        /// How a field last sown as `sown` (or never) looks at `now`.
        pub fn of(sown: Option<&Sown>, now: WorldTime) -> Look {
            let crop = sown.and_then(|sown| crate::crop::of(sown.plant));
            match (sown, crop) {
                (Some(sown), Some(crop)) => Look {
                    growing: crop.piece(crop.growth(sown.at, now)),
                    stubble: crop.stubble.as_deref(),
                    sown: sown.tiles,
                    reaped: sown.reaped_tiles(),
                },
                _ => Look {
                    growing: None,
                    stubble: None,
                    sown: 0,
                    reaped: 0,
                },
            }
        }

        /// The piece the `nth` tile in row order is drawn as.
        pub fn piece(&self, nth: u32) -> &'static str {
            let drawn = match nth {
                nth if nth < self.reaped => self.stubble,
                nth if nth < self.sown => self.growing,
                _ => None,
            };
            drawn.unwrap_or(FALLOW)
        }
    }

    /// A `Field` for each garden of `grounds` its row gives a farm, under
    /// `settlement`, its farm's house number by `house_of` its lot id.
    pub fn spawn_fields(
        world: &mut World,
        grounds: &[Ground],
        house_of: impl Fn(&str) -> Option<u16>,
        settlement: Entity,
    ) {
        let mut nth: std::collections::HashMap<u16, u16> = std::collections::HashMap::new();
        for ground in grounds.iter().filter(|ground| ground.kind == Lay::Garden) {
            let Some(farm) = ground.farm.as_deref().and_then(&house_of) else {
                continue;
            };
            let at = nth.entry(farm).or_default();
            world.spawn((
                Field {
                    farm,
                    low: ground.low,
                    size: ground.size,
                    nth: *at,
                },
                FieldOf(settlement),
            ));
            *at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Long Field's farmhouse works the long field's three strips, one for
    /// each crop it turns through, and a house that is no farm works none.
    #[test]
    fn a_farm_works_the_fields_its_row_names() {
        let farm = |id: &str| {
            standing()
                .find(|standing| {
                    standing.settlement.slug == "long-field-village" && standing.lot.id == id
                })
                .map(|standing| {
                    crate::structures::houses()
                        .find(|house| house.id == standing.house)
                        .expect("a standing house")
                })
                .expect("a Long Field lot")
        };
        let fields = fields_of(&farm("farmhouse"));
        assert_eq!(fields.len(), 3);
        assert_eq!(
            fields[0].name.as_deref(),
            Some("the long field's west strip")
        );
        assert!(
            fields
                .iter()
                .all(|field| field.size == bevy_math::IVec2::new(4, 17))
        );
        assert!(fields_of(&farm("inn")).is_empty() && !farms(&farm("inn")));
    }

    /// A field sown along part of its rows draws its sown tiles as the crop
    /// and the rest fallow, then its reaped tiles as stubble, and wheat sown
    /// in spring stands ripe by summer.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_field_looks_as_far_as_it_was_sown_and_reaped() {
        use crate::clock::WorldTime;
        let wheat = crate::crop::of(crate::items::item::WHEAT).expect("wheat");
        let spring = WorldTime::from_days(f64::from(wheat.sown_from) + 0.5);
        let mut sown = Sown {
            field: bevy_math::IVec2::ZERO,
            plant: wheat.plant,
            at: spring,
            tiles: 5,
            left: 0,
            reaped: false,
        };
        let fresh = Look::of(Some(&sown), spring);
        assert_eq!(fresh.piece(0), wheat.stages[0]);
        assert_eq!(fresh.piece(5), FALLOW);
        assert_eq!(Look::of(None, spring).piece(0), FALLOW);
        let summer = WorldTime::from_days(spring.days() + 6.0);
        let ripe = Look::of(Some(&sown), summer);
        assert_eq!(Some(ripe.piece(4)), wheat.stages.last().map(String::as_str));
        sown.left = 3;
        let reaping = Look::of(Some(&sown), summer);
        assert_eq!(Some(reaping.piece(1)), wheat.stubble.as_deref());
        assert_eq!(reaping.piece(2), ripe.piece(2));
        assert_ne!(reaping, ripe, "a tile reaped was not drawn again");
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn a_field_holds_its_own_tiles_and_the_nearest_is_one_of_them() {
        use bevy_math::IVec2;
        let field = Field {
            farm: 0,
            low: IVec2::new(10, 20),
            size: IVec2::new(3, 2),
            nth: 0,
        };
        assert!(field.rows().iter().all(|tile| field.holds(*tile)));
        assert!(!field.holds(IVec2::new(13, 20)) && !field.holds(IVec2::new(10, 19)));
        assert_eq!(field.nearest(IVec2::new(40, 0)), IVec2::new(12, 20));
    }

    /// A field's rows run back and forth, every tile once.
    #[cfg(feature = "bevy")]
    #[test]
    fn a_fields_rows_snake_over_every_tile() {
        let field = Field {
            farm: 0,
            low: bevy_math::IVec2::new(10, 20),
            size: bevy_math::IVec2::new(3, 2),
            nth: 0,
        };
        let rows = field.rows();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[2], bevy_math::IVec2::new(12, 20));
        assert_eq!(rows[3], bevy_math::IVec2::new(12, 21));
        let mut seen = rows.clone();
        seen.sort_by_key(|tile| (tile.x, tile.y));
        seen.dedup();
        assert_eq!(seen.len(), 6);
    }

    /// A generated place's farmhouse works the field laid at the head of its
    /// plot, named for it as a laid settlement's are.
    #[test]
    fn a_generated_farm_works_the_field_behind_it() {
        let worked = (-6..=6)
            .flat_map(|y| (-6..=6).map(move |x| bevy_math::IVec2::new(x, y)))
            .filter_map(crate::generated::place)
            .filter(|place| place.tier >= crate::settle_gen::Tier::Town)
            .flat_map(|place| place.houses.clone())
            .any(|raised| farms(&raised.house));
        assert!(worked, "no generated farm works a field");
    }
}
