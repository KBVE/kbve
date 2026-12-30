//! Laid pieces that hold things: a barrel in a house or on a market's ground,
//! as many squares as its `docs/itemdb` row's `container` says. Each is
//! someone's: a household's where one sleeps, else the town's, or a
//! player's once one is set down by them.

use bevy_math::{IVec2, Vec2};

use crate::TILE_SIZE;
use crate::items::{self, ItemKey};
use crate::structures::{Storey, house_at};
use crate::wear::Where;

/// A vessel by where it stands.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vessel {
    /// The tile under its middle.
    pub tile: IVec2,
    /// The floor it stands on.
    pub storey: Storey,
}

impl Vessel {
    /// The vessel whose piece stands with its origin at `origin`.
    pub fn at(origin: Vec2, storey: Storey) -> Vessel {
        Vessel {
            tile: (origin / TILE_SIZE as f32).floor().as_ivec2(),
            storey,
        }
    }

    /// The middle of its tile, in world pixels.
    pub fn middle(self) -> Vec2 {
        (self.tile.as_vec2() + Vec2::splat(0.5)) * TILE_SIZE as f32
    }

    /// The piece laid there, if it holds things: its name, and its squares.
    pub fn piece(self) -> Option<(String, usize)> {
        crate::furnished::near(self.middle(), self.storey, TILE_SIZE as f32, |piece| {
            squares(piece).is_some()
        })
        .into_iter()
        .find(|(_, origin)| Vessel::at(*origin, self.storey) == self)
        .and_then(|(piece, _)| squares(&piece).map(|held| (piece, held)))
    }

    /// Where what is in it sits: see [`keeps`].
    pub fn keeps(self) -> Where {
        self.piece().map_or(Where::Open, |(piece, _)| keeps(&piece))
    }

    /// Whose it is as laid. A player's is held by the authority, never laid.
    pub fn keeper(self) -> Keeper {
        match house_at(self.middle()) {
            Some(house) if house.sleeps_a_household() => Keeper::Household(house.corner),
            _ => Keeper::Town,
        }
    }
}

/// Whose a vessel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeper {
    /// The household sleeping in the house it stands in, by the house's
    /// south-west inside tile.
    Household(IVec2),
    /// The town's: in a hall, a store or out on its ground.
    Town,
    /// The player who set it down.
    Player(u64),
}

/// Squares the piece `piece` holds as laid, if its row is a container. None
/// for a counter: a town's stall is a shop, and holds only once set down.
pub fn squares(piece: &str) -> Option<usize> {
    let (row, _) = items::placed_as(piece)?;
    (!crate::furnished::sold_over(piece))
        .then(|| holds(ItemKey(row.key as u16)))
        .flatten()
}

/// Squares the row of `key` says it holds.
fn holds(key: ItemKey) -> Option<usize> {
    let held = items::get(key).container.as_ref()?.storage_slots?;
    (held > 0).then_some(held as usize)
}

/// Where what is in the piece `piece` sits, by its row's `container.keeps`.
pub fn keeps(piece: &str) -> Where {
    items::placed_as(piece).map_or(Where::Open, |(row, _)| {
        Where::inside(ItemKey(row.key as u16))
    })
}

/// A vessel a player set down out of their bag: where it stands, the item it
/// was, and whose it is. The server holds what is in it.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "bevy", derive(bevy_ecs::prelude::Component))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    /// Where it stands.
    pub vessel: Vessel,
    /// The item it was set down from.
    pub item: ItemKey,
    /// The player whose it is, by the wire's id.
    pub owner: u64,
}

impl Laid {
    /// The piece it is drawn as.
    pub fn piece(&self) -> Option<&'static str> {
        set_down_as(self.item).map(|(piece, _)| piece)
    }

    /// Whether it is a stall, which sells what is in it.
    pub fn sells(&self) -> bool {
        self.piece().is_some_and(crate::furnished::sold_over)
    }

    /// Half its widest side, in world pixels. A stall fills its tile, as a
    /// client whose rows cannot set one down walks round it.
    pub fn half(&self) -> f32 {
        let half = self
            .piece()
            .filter(|_| !self.sells())
            .and_then(items::footprint_of)
            .map_or(0.5, |(low, high)| (high - low).max_element() / 2.0);
        half * TILE_SIZE as f32
    }
}

/// How far from a body a vessel is set down, at most, in world pixels.
pub const SETS_DOWN_WITHIN: f32 = 2.0 * TILE_SIZE as f32;

/// Whether `owner`, at `from`, may set a vessel down at `at` on `storey`:
/// within reach, inside a house they hold a deed to, on a tile no piece
/// and nothing else set down holds, and where it leaves the house as
/// walkable as it was. Asked by the server, and by the client to show where
/// it would go.
pub fn may_set_down<'a, 'b>(
    at: Vec2,
    storey: Storey,
    from: Vec2,
    owner: u64,
    deeds: impl IntoIterator<Item = &'b crate::deed::Deed>,
    laid: impl IntoIterator<Item = &'a Laid>,
) -> bool {
    let vessel = Vessel::at(at, storey);
    if from.distance(at) > SETS_DOWN_WITHIN {
        return false;
    }
    let Some(house) = house_at(vessel.middle()) else {
        return false;
    };
    if !deeds
        .into_iter()
        .any(|deed| deed.holds_house(house.id, owner))
    {
        return false;
    }
    let taken: Vec<IVec2> = laid
        .into_iter()
        .filter(|laid| laid.vessel.storey == storey)
        .map(|laid| laid.vessel.tile)
        .collect();
    !taken.contains(&vessel.tile)
        && vessel.piece().is_none()
        && crate::structures::leaves_ways_clear(vessel.tile, storey, &taken)
}

/// `at`, feet `feet` wide, pushed out of any vessel in `laid` on its storey
/// that it stands in: one set down is solid, as a cart is. `storey` is asked
/// only when one is near.
pub fn clear_of_laid<'a>(
    at: Vec2,
    feet: f32,
    storey: impl FnOnce() -> Storey,
    laid: impl IntoIterator<Item = &'a Laid>,
) -> Vec2 {
    // Wider than any vessel, so most are passed over before a row is read.
    let near = TILE_SIZE as f32 + feet;
    let storey = std::cell::LazyCell::new(storey);
    let mut out = at;
    for laid in laid {
        let middle = laid.vessel.middle();
        let off = out - middle;
        if off.length_squared() >= near * near || laid.vessel.storey != *storey {
            continue;
        }
        let reach = laid.half() + feet;
        if off.length_squared() < reach * reach {
            out = middle + off.try_normalize().unwrap_or(Vec2::NEG_Y) * reach;
        }
    }
    out
}

/// What an item is set down as, if it is a vessel: the piece it is laid as,
/// first of its turns, and how many squares it holds.
pub fn set_down_as(key: ItemKey) -> Option<(&'static str, usize)> {
    let place = items::get(key).place.as_ref()?;
    let piece = place.turned.first().unwrap_or(&place.piece).as_str();
    holds(key).map(|held| (piece, held))
}

/// What a vessel laid as `piece` is laid with: every row tagged as its own
/// row's `holds-<tag>` says, a barrel's goods where it says nothing, so a
/// sack is not laid with ale nor a chest with carrots.
pub fn kept_in(piece: &str) -> Vec<ItemKey> {
    let holds = items::placed_as(piece)
        .and_then(|(row, _)| row.tags.iter().find_map(|tag| tag.strip_prefix("holds-")));
    items::tagged(holds.unwrap_or("barrelled"))
}

/// How far from a vessel's middle a body reaches into it, in world pixels.
pub const REACHES_IN: f32 = 1.5 * TILE_SIZE as f32;

/// Whether a body on `storey` at `at` can reach into `vessel`.
pub fn reaches_in(vessel: Vessel, at: Vec2, storey: Storey) -> bool {
    storey == vessel.storey && vessel.middle().distance(at) <= REACHES_IN
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settlement::settlements;

    fn barrels() -> Vec<Vessel> {
        crate::structures::houses()
            .flat_map(|house| {
                house
                    .pieces()
                    .into_iter()
                    .filter(|(placed, _)| placed.piece == "barrel")
                    .map(move |(placed, layer)| {
                        Vessel::at(
                            house.origin() + placed.at * TILE_SIZE as f32,
                            Storey(layer.storey),
                        )
                    })
            })
            .collect()
    }

    #[test]
    fn a_barrel_holds_what_its_row_says() {
        assert_eq!(squares("barrel"), Some(12));
        assert_eq!(squares("bench"), None);
    }

    /// A town's stall is a shop and no store; one set down holds its row's
    /// squares and is walked round by its tile, as an older client does.
    #[test]
    fn a_stall_holds_only_once_set_down() {
        assert_eq!(squares("stall_s"), None);
        assert_eq!(
            set_down_as(items::item::MARKET_STALL),
            Some(("stall_s", 12))
        );
        let laid = |item| Laid {
            vessel: Vessel::at(Vec2::ZERO, Storey::GROUND),
            item,
            owner: 7,
        };
        let stall = laid(items::item::MARKET_STALL);
        assert!(stall.sells() && !laid(items::item::BARREL).sells());
        assert_eq!(stall.half(), TILE_SIZE as f32 / 2.0);
    }

    #[test]
    fn a_laid_barrel_is_found_where_it_stands() {
        let barrels = barrels();
        assert!(!barrels.is_empty(), "the rows lay barrels in houses");
        for barrel in barrels.iter().take(20) {
            let (piece, held) = barrel.piece().expect("its piece");
            assert_eq!(piece, "barrel");
            assert_eq!(held, 12);
        }
    }

    #[test]
    fn a_storehouse_barrel_is_the_towns_and_a_homes_its_households() {
        let keepers: Vec<Keeper> = barrels().into_iter().map(Vessel::keeper).collect();
        assert!(keepers.contains(&Keeper::Town));
        assert!(
            keepers
                .iter()
                .any(|keeper| matches!(keeper, Keeper::Household(_)))
        );
    }

    #[test]
    fn every_store_is_kept_with_its_own_kind_of_goods() {
        for (piece, tag) in [
            ("barrel", "barrelled"),
            ("cask_s", "tapped"),
            ("crate", "crated"),
            ("sack", "sacked"),
            ("chest", "chested"),
        ] {
            let kept = kept_in(piece);
            assert!(!kept.is_empty(), "{piece} is laid with nothing");
            assert_eq!(kept, items::tagged(tag), "{piece}");
            assert!(squares(piece).is_some(), "{piece} holds nothing");
        }
    }

    #[test]
    fn a_market_barrel_out_on_the_ground_is_found_too() {
        let ground: Vec<Vessel> = settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .filter(|prop| prop.piece == "barrel")
            .map(|prop| Vessel::at(prop.at * TILE_SIZE as f32, Storey::GROUND))
            .collect();
        for barrel in ground.iter().take(5) {
            assert_eq!(barrel.keeper(), Keeper::Town);
            assert!(barrel.piece().is_some());
        }
    }

    #[test]
    fn a_vessel_is_reached_only_from_its_own_storey() {
        let barrel = barrels()[0];
        assert!(reaches_in(barrel, barrel.middle(), barrel.storey));
        assert!(!reaches_in(
            barrel,
            barrel.middle(),
            Storey(barrel.storey.0 + 1)
        ));
        assert!(!reaches_in(
            barrel,
            barrel.middle() + Vec2::splat(REACHES_IN),
            barrel.storey
        ));
    }

    /// A body walking into a barrel set down stops at its side, on its own
    /// floor only; one beside it walks on.
    #[test]
    fn a_set_down_barrel_is_walked_round() {
        let laid = Laid {
            vessel: Vessel::at(Vec2::splat(8.5) * TILE_SIZE as f32, Storey::GROUND),
            item: items::item::BARREL,
            owner: 7,
        };
        let middle = laid.vessel.middle();
        let feet = 3.5;
        let into = middle + Vec2::X * 2.0;
        let out = clear_of_laid(into, feet, || Storey::GROUND, [&laid]);
        assert!((out.distance(middle) - (laid.half() + feet)).abs() < 0.01);
        assert!(out.x > middle.x, "pushed back the way it came");
        assert_eq!(clear_of_laid(into, feet, || Storey(1), [&laid]), into);
        let beside = middle + Vec2::X * TILE_SIZE as f32;
        assert_eq!(
            clear_of_laid(beside, feet, || Storey::GROUND, [&laid]),
            beside
        );
    }
}
