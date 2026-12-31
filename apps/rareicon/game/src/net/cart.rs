//! A cart taken by the shafts or let go, asked of the server, and whose hands
//! are on each told apart: only the wire knows which player is this end's.
//! Its bed, a barrel, or a shop's shelf, opened, loaded, unloaded and bought
//! from, asked of the server too.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{
    Buy, Companion, Hitch, Laden, Look, Ride, Sell, SetDown, Store, Stow, TakeUp,
};
use mmorpg_net::{GameChannel, PlayerId, TargetId};
use rareicon_world::furnished::Deal;
use rareicon_world::items::Pack;
use rareicon_world::thievery::Lock;

use crate::GameSet;
use crate::scenery::cart::Cart;
use crate::scenery::harvest::{Asked, Deed, Requested, What};
use crate::ui::bed::{Bed, Kept, Whose};
use crate::ui::drag::{Dropped, LetGo, Square};
use crate::ui::inventory::Carried;
use crate::ui::thievery::Open as Pick;
use crate::ui::{Open, Panel};

pub struct NetCartPlugin;

impl Plugin for NetCartPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Opening>().add_systems(
            Update,
            (
                (ask.after(Asked), look, mine, hear_laden, shut)
                    .chain()
                    .in_set(GameSet::Simulate),
                (stow.after(LetGo), set_down).in_set(GameSet::Input),
            ),
        );
    }
}

/// A cart's bed or a shop's shelf asked open, by its deed, and what it is
/// called.
#[derive(Message, Clone, Copy)]
pub(crate) struct Opening(pub(crate) Kept, pub(crate) &'static str);

/// The store a window shows; none for a party member's bag, which is not
/// looked into but already told of in its `Bagged`.
pub(super) fn store(kept: Kept) -> Option<Store> {
    match kept {
        Kept::Cart(cart) => Some(Store::Cart(cart)),
        Kept::Shop(house) => Some(Store::Shop(house)),
        Kept::Vessel(vessel) => Some(Store::Vessel(vessel)),
        Kept::Vault(owner) => Some(Store::Vault(owner)),
        Kept::Member(_) => None,
    }
}

fn kept(store: Store) -> Option<Kept> {
    match store {
        Store::Cart(cart) => Some(Kept::Cart(cart)),
        Store::Shop(house) => Some(Kept::Shop(house)),
        Store::Vessel(vessel) => Some(Kept::Vessel(vessel)),
        Store::Vault(owner) => Some(Kept::Vault(owner)),
        Store::Body(_) => None,
    }
}

fn ask(
    me: Option<Res<super::connect::Me>>,
    mut asked: MessageReader<Requested>,
    mut looks: MessageWriter<Opening>,
    mut senders: Query<&mut MessageSender<Hitch>, With<Connected>>,
    mut riding: Query<&mut MessageSender<Ride>, With<Connected>>,
    mut taking: Query<&mut MessageSender<TakeUp>, With<Connected>>,
    mut buying: Query<&mut MessageSender<Buy>, With<Connected>>,
    mut selling: Query<&mut MessageSender<Sell>, With<Connected>>,
) {
    for asked in asked.read() {
        let shafts = match (asked.found.what, asked.deed) {
            (What::Sign(sign), Deed::Open) => {
                looks.write(Opening(Kept::Shop(sign.house), sign.name));
                continue;
            }
            // A bank's counter opens the player's own vault.
            (What::Piece(piece), Deed::Open) if piece.vault => {
                if let Some(me) = me.as_deref() {
                    looks.write(Opening(Kept::Vault(me.0.player_id), "Your vault"));
                }
                continue;
            }
            (What::Piece(piece), Deed::Buy) => {
                if let (Some(Deal::Buy(holding)), Ok(mut sender)) =
                    (piece.deal, buying.single_mut())
                {
                    sender.send::<GameChannel>(Buy(holding));
                }
                continue;
            }
            (What::Piece(piece), Deed::Sell) => {
                if let (Some(Deal::Sell(holding)), Ok(mut sender)) =
                    (piece.deal, selling.single_mut())
                {
                    sender.send::<GameChannel>(Sell(holding));
                }
                continue;
            }
            (What::Piece(piece), Deed::TakeUp) => {
                if let (Some(vessel), Ok(mut sender)) = (piece.vessel, taking.single_mut()) {
                    sender.send::<GameChannel>(TakeUp(vessel));
                }
                continue;
            }
            (What::Piece(piece), Deed::Open) if let Some(vessel) = piece.vessel => {
                looks.write(Opening(Kept::Vessel(vessel), piece.name));
                continue;
            }
            // A stall is a shop by the tile it stands on.
            (What::Piece(piece), Deed::Open) => {
                let tile = (piece.at / rareicon_world::TILE_SIZE as f32)
                    .floor()
                    .as_ivec2();
                looks.write(Opening(Kept::Shop(tile), piece.name));
                continue;
            }
            (What::Cart(shafts), _) => shafts,
            _ => continue,
        };
        let on = match asked.deed {
            Deed::Board | Deed::Alight => {
                if let Ok(mut sender) = riding.single_mut()
                    && (asked.deed == Deed::Alight || asked.found.in_reach)
                {
                    sender.send::<GameChannel>(Ride {
                        cart: shafts.cart,
                        on: asked.deed == Deed::Board,
                    });
                }
                continue;
            }
            Deed::Hitch if asked.found.in_reach => true,
            Deed::LetGo => false,
            Deed::Open => {
                looks.write(Opening(Kept::Cart(shafts.cart), shafts.name));
                continue;
            }
            _ => continue,
        };
        if let Ok(mut sender) = senders.single_mut() {
            sender.send::<GameChannel>(Hitch {
                cart: shafts.cart,
                on,
            });
        }
    }
}

fn mine(me: Option<Res<super::connect::Me>>, mut carts: Query<&mut Cart>) {
    let me = me.map(|me| me.0.player_id);
    for mut cart in &mut carts {
        let mine = cart.held_by.is_some() && cart.held_by == me;
        if cart.mine != mine {
            cart.mine = mine;
        }
    }
}

/// The bed asked open shows its window at once, waiting on what is in it.
fn look(
    mut opening: MessageReader<Opening>,
    mut bed: ResMut<Bed>,
    mut open: ResMut<Open>,
    mut senders: Query<&mut MessageSender<Look>, With<Connected>>,
) {
    for Opening(asked, title) in opening.read() {
        if bed.kept == Some(*asked) && bed.goods.is_some() {
            continue;
        }
        let (Ok(mut sender), Some(asking)) = (senders.single_mut(), store(*asked)) else {
            continue;
        };
        if let Some(was) = bed.kept.and_then(store) {
            sender.send::<GameChannel>(Look {
                store: was,
                open: false,
            });
        }
        sender.send::<GameChannel>(Look {
            store: asking,
            open: true,
        });
        *bed = Bed {
            kept: Some(*asked),
            title,
            keeps: Some(asked.keeps()),
            ..Bed::default()
        };
        if !open.is_open(Panel::Goods) {
            open.toggle(Panel::Goods);
        }
        if !open.is_open(Panel::Bag) {
            open.toggle(Panel::Bag);
        }
    }
}

fn hear_laden(
    me: Option<Res<super::connect::Me>>,
    mut picks: MessageWriter<Pick>,
    mut receivers: Query<&mut MessageReceiver<Laden>>,
    mut bed: ResMut<Bed>,
    mut open: ResMut<Open>,
) {
    let me = me.map(|me| me.0.player_id);
    for mut receiver in receivers.iter_mut() {
        for laden in receiver.receive() {
            if bed.kept.is_none() || bed.kept != kept(laden.store) {
                continue;
            }
            bed.sells = laden.sells;
            bed.whose = match (laden.owner, laden.store) {
                (Some(owner), _) if Some(owner) == me => Whose::Yours,
                // A barrel nobody set down is its household's or its town's.
                (None, Store::Vessel(_)) | (Some(_), _) => Whose::Theirs,
                (None, _) => Whose::Nobody,
            };
            match laden.slots {
                Some(slots) => {
                    let mut goods = Pack::of(slots.len());
                    for (square, stack) in goods.slots.iter_mut().zip(slots) {
                        *square = stack.map(Into::into);
                    }
                    bed.goods = Some(goods);
                }
                // Someone else's: its lid is locked, and the lock is there to
                // be picked.
                None if bed.whose == Whose::Theirs => {
                    bed.goods = None;
                    match laden.store {
                        Store::Cart(cart) => {
                            picks.write(Pick::Lock(Lock::Cart(cart)));
                        }
                        Store::Vessel(vessel) => {
                            picks.write(Pick::Lock(Lock::Vessel(vessel)));
                        }
                        // A vault is only ever its owner's, and has no lock.
                        Store::Body(_) | Store::Shop(_) | Store::Vault(_) => {}
                    }
                }
                None => {
                    info!("goods: out of reach");
                    *bed = Bed::default();
                    if open.is_open(Panel::Goods) {
                        open.toggle(Panel::Goods);
                    }
                }
            }
        }
    }
}

/// A window shut on this end tells the server to stop telling it.
fn shut(
    open: Res<Open>,
    bed: Res<Bed>,
    mut was: Local<Option<Kept>>,
    mut senders: Query<&mut MessageSender<Look>, With<Connected>>,
) {
    let now = bed.kept.filter(|_| open.is_open(Panel::Goods));
    if *was == now {
        return;
    }
    if let (Some(gone), Ok(mut sender)) = ((*was).and_then(store), senders.single_mut())
        && now.and_then(store) != Some(gone)
    {
        sender.send::<GameChannel>(Look {
            store: gone,
            open: false,
        });
    }
    *was = now;
}

/// A barrel clicked in the bag asked set down in front of the body that
/// carries it; the server says whether it was. A Shift or Alt click is the
/// bag's hand-over or offer, not this.
fn set_down(
    mut clicked: MessageReader<crate::ui::drag::Clicked>,
    carried: Carried,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    bodies: Query<&Transform>,
    mut senders: Query<&mut MessageSender<SetDown>, With<Connected>>,
) {
    let (Some(bag), Some(who), Ok(mut sender)) =
        (carried.get(), carried.who(), senders.single_mut())
    else {
        clicked.clear();
        return;
    };
    let Ok(body) = bodies.get(who) else {
        clicked.clear();
        return;
    };
    let modified = crate::ui::bag::held(keys.as_deref()) != (false, false);
    for crate::ui::drag::Clicked(square) in clicked.read() {
        let Some(square) = sets_down(&bag.0, *square, modified) else {
            continue;
        };
        sender.send::<GameChannel>(SetDown {
            square: square as u8,
            at: crate::scenery::laid::spot(body.translation.truncate()),
        });
    }
}

/// The bag square a click asks set down: one holding a vessel, clicked
/// with no modifier held.
fn sets_down(
    bag: &Pack<crate::ui::inventory::Stack>,
    square: Square,
    modified: bool,
) -> Option<usize> {
    let Square::Bag(square) = square else {
        return None;
    };
    let stack = bag.slots.get(square).copied().flatten()?;
    let key = rareicon_world::items::Stack::from(stack).item.key()?;
    (!modified && rareicon_world::vessel::set_down_as(key).is_some()).then_some(square)
}

/// Where a square of the bag or the open window is, as the server names it:
/// a party member's bag is that body's own.
fn asked(
    square: Square,
    body: TargetId,
    kept: Option<Kept>,
    name: impl Fn(Entity) -> Option<TargetId>,
) -> Option<(Store, usize)> {
    match (square, kept) {
        (Square::Bag(at), _) => Some((Store::Body(body), at)),
        (Square::Bed(at), Some(Kept::Member(who))) => Some((Store::Body(name(who)?), at)),
        (Square::Bed(at), Some(kept)) => Some((store(kept)?, at)),
        (Square::Bed(_), None) => None,
        // A garment on or off is a put-on or a take-off, see `pack::change`.
        (Square::Worn(_), _) => None,
    }
}

/// Every drop between squares, asked of the server.
fn stow(
    mut dropped: MessageReader<Dropped>,
    carried: Carried,
    bodies: Query<(Option<&PlayerId>, Option<&Companion>)>,
    bed: Res<Bed>,
    mut senders: Query<&mut MessageSender<Stow>, With<Connected>>,
) {
    let body = carried
        .who()
        .and_then(|who| bodies.get(who).ok())
        .and_then(|(id, companion)| super::pack::named(id, companion));
    let (Some(body), Ok(mut sender)) = (body, senders.single_mut()) else {
        dropped.clear();
        return;
    };
    let name = |who: Entity| {
        bodies
            .get(who)
            .ok()
            .and_then(|(id, companion)| super::pack::named(id, companion))
    };
    let store = |square: Square| asked(square, body, bed.kept, name);
    for drop in dropped.read() {
        let (Some((from, square)), Some((to, into))) = (store(drop.from), store(drop.onto)) else {
            continue;
        };
        sender.send::<GameChannel>(Stow {
            from,
            to,
            square: square as u8,
            count: drop.count,
            into: Some(into as u8),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::inventory::Stack;

    fn bag_with_a_barrel() -> Pack<Stack> {
        let mut bag = Pack::of(4);
        bag.slots[1] = Some(Stack::Tool {
            key: rareicon_world::items::item::BARREL,
            count: 1,
            worn: rareicon_world::wear::Stamp::NEW,
        });
        bag
    }

    /// A Shift or Alt click on a barrel is a hand-over or an offer, and does
    /// not set it down as well.
    #[test]
    fn only_a_plain_click_sets_a_barrel_down() {
        let bag = bag_with_a_barrel();
        assert_eq!(sets_down(&bag, Square::Bag(1), false), Some(1));
        assert_eq!(sets_down(&bag, Square::Bag(1), true), None);
        assert_eq!(sets_down(&bag, Square::Bag(0), false), None);
        assert_eq!(sets_down(&bag, Square::Bed(1), false), None);
    }

    /// A drop on a party member's bag is asked of the server as a pass into
    /// that body's square, and a cart's square as the cart's.
    #[test]
    fn a_member_window_square_is_that_bodys_own() {
        let me = TargetId::Player(7);
        let friend = Entity::from_raw_u32(9).unwrap();
        let mine = TargetId::Companion { owner: 7, slot: 1 };
        let name = |who: Entity| (who == friend).then_some(mine);
        let kept = Some(Kept::Member(friend));
        assert_eq!(
            asked(Square::Bed(4), me, kept, name),
            Some((Store::Body(mine), 4))
        );
        assert_eq!(
            asked(Square::Bag(2), me, kept, name),
            Some((Store::Body(me), 2))
        );
        let cart = rareicon_world::transport::cart::CartId(0);
        assert_eq!(
            asked(Square::Bed(1), me, Some(Kept::Cart(cart)), name),
            Some((Store::Cart(cart), 1))
        );
        assert_eq!(asked(Square::Bed(1), me, None, name), None);
    }
}
