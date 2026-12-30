//! The furniture round a body, wherever it was laid: a house's pieces on the
//! body's storey, or the props of a settlement's or a generated place's open
//! ground. A seat and a station are both found by this.

use bevy_math::Vec2;

use crate::TILE_SIZE;
use crate::settlement::{Prop, settlements};
use crate::structures::{Storey, furniture};

/// Each piece `keep` picks round a body at `at` on `storey`, at its origin in
/// world pixels: every one on that storey of the house the body is in, or,
/// out on the ground, the open ground's within `reach` of it.
pub fn near(
    at: Vec2,
    storey: Storey,
    reach: f32,
    keep: impl Fn(&str) -> bool,
) -> Vec<(String, Vec2)> {
    let indoors = furniture(at, storey, &keep);
    if !indoors.is_empty() || storey != Storey::GROUND {
        return indoors
            .into_iter()
            .map(|(piece, origin)| (piece.to_string(), origin))
            .collect();
    }
    let tile = TILE_SIZE as f32;
    let mut found = Vec::new();
    let mut ground = |props: &[Prop]| {
        found.extend(
            props
                .iter()
                .filter(|prop| (prop.at * tile).distance(at) < reach && keep(&prop.piece))
                .map(|prop| (prop.piece.clone(), prop.at * tile)),
        );
    };
    for settlement in settlements() {
        ground(&settlement.props);
    }
    crate::generated::find::<()>(crate::world_to_tile(at), |place| {
        ground(&place.row.props);
        None
    });
    found
}

/// Whether `piece` is a counter things are sold over, a stall or a trade's
/// own: its row is tagged `shop`.
pub fn sold_over(piece: &str) -> bool {
    !piece.ends_with("_closed")
        && crate::items::placed_as(piece)
            .is_some_and(|(row, _)| row.tags.iter().any(|tag| tag == "shop"))
}

/// The stall laid on `tile`, out on a place's open ground.
pub fn stall_at(tile: bevy_math::IVec2) -> Option<Prop> {
    let tile_size = TILE_SIZE as f32;
    let middle = (tile.as_vec2() + Vec2::splat(0.5)) * tile_size;
    near(middle, Storey::GROUND, tile_size, sold_over)
        .into_iter()
        .map(|(piece, origin)| Prop {
            piece,
            at: origin / tile_size,
            up: 0.0,
        })
        .find(|prop| prop.at.floor().as_ivec2() == tile)
}

/// The open stall whose keeper stands at `at`: the one at its counter.
pub fn open_stall_near(at: Vec2, now: crate::WorldTime) -> Option<Prop> {
    let tile = TILE_SIZE as f32;
    near(at, Storey::GROUND, 2.0 * tile, sold_over)
        .into_iter()
        .map(|(piece, origin)| Prop {
            piece,
            at: origin / tile,
            up: 0.0,
        })
        .find(|stall| crate::villagers::stall_open(stall, now))
}

/// A laid piece as a pointer finds it: where it stands, what its
/// `docs/itemdb` row calls it, how far it spreads from its middle, and
/// whether it is somewhere things are sold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    /// Its origin, in world pixels.
    pub at: Vec2,
    /// Its row's name.
    pub name: &'static str,
    /// Half its widest side, in world pixels.
    pub half: f32,
    /// Its row is tagged `shop`: a market stall.
    pub shop: bool,
    /// A shop open to be bought from now: a stall its keeper is at.
    pub open: bool,
    /// Where it is kept, if it holds things: a barrel.
    pub vessel: Option<crate::vessel::Vessel>,
    /// A bank's counter, where a player's vault is opened.
    pub vault: bool,
    /// A vessel this end's player set down, to be taken back up.
    pub yours: bool,
    /// Its row is tagged `post`: a town's post box, where letters are read.
    pub post: bool,
    /// A front step, and what is to be done there with what it sells.
    pub deal: Option<Deal>,
    /// A stack lying on the ground, by its id: picked up.
    pub lying: Option<u64>,
    /// What is sold over it, as its keeper's row says: nothing but at a
    /// counter.
    pub sells: &'static [crate::items::ItemKey],
}

/// What a front step offers a player: a house or a town's charter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    /// For sale.
    Buy(crate::deed::Holding),
    /// Theirs, to be sold back.
    Sell(crate::deed::Holding),
}

/// Every piece with a `docs/itemdb` row within `reach` of `at` on `storey`,
/// found as [`near`] finds them.
pub fn pieces_near(at: Vec2, storey: Storey, reach: f32, now: crate::WorldTime) -> Vec<Piece> {
    let tile = TILE_SIZE as f32;
    near(at, storey, reach, |piece| {
        crate::items::placed_as(piece).is_some()
    })
    .into_iter()
    .filter_map(|(piece, origin)| {
        let (row, _) = crate::items::placed_as(&piece)?;
        let half = crate::items::footprint_of(&piece)
            .map_or(0.5, |(low, high)| (high - low).max_element() / 2.0);
        let shop = row.tags.iter().any(|tag| tag == "shop");
        let post = row.tags.iter().any(|tag| tag == "post");
        let prop = Prop {
            piece: piece.clone(),
            at: origin / tile,
            up: 0.0,
        };
        let open = shop && crate::villagers::stall_open(&prop, now);
        let sells = match shop {
            true => crate::villagers::wares(&prop).map_or(&[][..], |(wares, _)| wares),
            false => &[],
        };
        let vessel =
            crate::vessel::squares(&piece).map(|_| crate::vessel::Vessel::at(origin, storey));
        let vault = piece.starts_with("counter") && crate::stock::bank_at(origin);
        Some(Piece {
            at: origin,
            name: row.name.as_str(),
            half: half * tile,
            shop,
            open,
            vessel,
            vault,
            yours: false,
            post,
            deal: None,
            lying: None,
            sells,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A market square's stalls are found round it, named by their row and
    /// known for shops.
    #[test]
    fn a_stall_is_found_named_and_known_for_a_shop() {
        let stall = settlements()
            .iter()
            .flat_map(|settlement| settlement.props.iter())
            .find(|prop| crate::villagers::wares(prop).is_some())
            .expect("a let stall");
        let at = stall.at * TILE_SIZE as f32;
        let found = pieces_near(
            at,
            Storey::GROUND,
            TILE_SIZE as f32,
            crate::WorldTime::default(),
        );
        let piece = found
            .iter()
            .find(|piece| piece.at == at)
            .expect("the stall round its own place");
        assert_eq!(piece.name, "Market Stall");
        assert!(piece.shop);
        assert!(piece.half > 0.0);
        assert!(!piece.post);
        assert_eq!(
            Some(piece.sells),
            crate::villagers::wares(stall).map(|(wares, _)| wares),
            "what it sells is not told before it opens"
        );
    }

    #[test]
    fn the_post_box_row_is_tagged_for_letters() {
        let (row, _) = crate::items::placed_as("post_box").expect("the post box's row");
        assert!(row.tags.iter().any(|tag| tag == "post"));
    }
}
