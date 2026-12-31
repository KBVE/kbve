//! Deeds players hold. A house a town keeps for sale is bought at its front
//! step for its price in copper, one each, and sold back there for what the
//! town gives: the price goes into the town's treasury, a charter's into its
//! faction's, and a sale back is paid out of the same or not made. What a
//! deed means -- whose a house's barrels are -- follows
//! from it being added or taken away, however that came about. Kept in
//! memory with the rest of what players hold.

use std::collections::HashMap;

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Buy, Companion, Driven, Position, Sell};
use rareicon_world::access::Door;
use rareicon_world::deed::{Deed, Holding};
use rareicon_world::great_doors::{DoorOpen, Swinging, hold};
use rareicon_world::homes::BOUGHT_WITHIN;
use rareicon_world::money::Purse;
use rareicon_world::structures::house_at;
use rareicon_world::vessel::Laid;

use crate::purse::{Purses, Till};
use crate::stow::Beds;

pub struct PropertyPlugin;

impl Plugin for PropertyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Holdings>()
            .init_resource::<Purses>()
            .add_observer(granted)
            .add_observer(given_up)
            .add_systems(FixedUpdate, (hear_buys, hear_sales))
            .add_systems(Update, hold_doors.before(Swinging));
    }
}

/// Every deed's entity, by what it is to.
#[derive(Resource, Default)]
pub(crate) struct Holdings(HashMap<Holding, Entity>);

impl Holdings {
    /// The deed to `holding`, if anyone holds it.
    pub(crate) fn of(&self, holding: Holding) -> Option<Entity> {
        self.0.get(&holding).copied()
    }
}

/// A deed granted: told to every end, kept by what it is to, and a house's
/// barrels or a cart's bed its holder's.
fn granted(
    deed: On<Add<Deed>>,
    deeds: Query<&Deed>,
    mut holdings: ResMut<Holdings>,
    mut beds: ResMut<Beds>,
    mut commands: Commands,
) {
    let Ok(held) = deeds.get(deed.entity) else {
        return;
    };
    holdings.0.insert(held.holding, deed.entity);
    if let Some(house) = held.house() {
        beds.held(house, held.holder);
    }
    if let Some(cart) = held.cart() {
        beds.cart_held(cart, held.holder);
    }
    commands
        .entity(deed.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// A deed given up: a house's barrels back to its town, a cart's bed open.
fn given_up(
    deed: On<Remove<Deed>>,
    deeds: Query<&Deed>,
    mut holdings: ResMut<Holdings>,
    mut beds: ResMut<Beds>,
) {
    let Ok(held) = deeds.get(deed.entity) else {
        return;
    };
    if holdings.0.get(&held.holding) == Some(&deed.entity) {
        holdings.0.remove(&held.holding);
    }
    if let Some(house) = held.house() {
        beds.let_go(house);
    }
    if let Some(cart) = held.cart() {
        beds.cart_let_go(cart);
    }
}

/// Each held house's doors shut to all but its holder's own, and let go of
/// once it is held no more: as deeds change, and as doors are dressed anew.
fn hold_doors(
    mut commands: Commands,
    deeds: Query<&Deed>,
    changed: Query<(), Changed<Deed>>,
    mut gone: RemovedComponents<Deed>,
    doors: Query<Ref<Door>>,
    held: Query<(Entity, &DoorOpen)>,
) {
    let moved = !changed.is_empty() || gone.read().count() > 0;
    if !moved && !doors.iter().any(|door| door.is_added()) {
        return;
    }
    let holders: HashMap<u16, u64> = deeds
        .iter()
        .filter_map(|deed| Some((deed.house()?, deed.holder)))
        .collect();
    for door in doors.iter().filter(|door| moved || door.is_added()) {
        hold(
            &mut commands,
            &held,
            door.hung,
            holders.get(&door.house).copied(),
        );
    }
}

/// A player's own body: who drives it, whose it is, where, and their
/// purse.
type Holder = (
    &'static ControlledBy,
    &'static PlayerId,
    &'static Position,
    &'static mut Purse,
);

fn hear_buys(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<Buy>)>,
    mut bodies: Query<Holder, (With<Driven>, Without<Companion>)>,
    deeds: Query<&Deed>,
    mut purses: ResMut<Purses>,
) {
    let mut bought: Vec<Deed> = Vec::new();
    for (link, mut receiver) in &mut links {
        for Buy(holding) in receiver.receive() {
            let Some((_, player, at, mut purse)) =
                bodies.iter_mut().find(|(owner, ..)| owner.owner == link)
            else {
                continue;
            };
            let held = deeds.iter().chain(&bought);
            if let Some(deed) = buy(holding, player.0, at.0, &mut purse, &mut purses, held) {
                bought.push(deed);
                commands.spawn(deed);
            }
        }
    }
}

fn hear_sales(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<Sell>)>,
    mut bodies: Query<Holder, (With<Driven>, Without<Companion>)>,
    deeds: Query<&Deed>,
    laid: Query<&Laid>,
    holdings: Res<Holdings>,
    mut purses: ResMut<Purses>,
) {
    // A sold deed is only despawned once this run is over, so a second Sell
    // for it in the same run would find it still held and be paid again.
    let mut sold: Vec<Entity> = Vec::new();
    for (link, mut receiver) in &mut links {
        for Sell(holding) in receiver.receive() {
            let Some((_, player, at, mut purse)) =
                bodies.iter_mut().find(|(owner, ..)| owner.owner == link)
            else {
                continue;
            };
            let Some(entity) = holdings.of(holding).filter(|deed| !sold.contains(deed)) else {
                continue;
            };
            let Ok(deed) = deeds.get(entity) else {
                continue;
            };
            if sell(deed, player.0, at.0, &mut purse, &mut purses, laid) {
                sold.push(entity);
                commands.entity(entity).despawn();
            }
        }
    }
}

/// Whether `at` is at `holding`'s front step.
fn at_the_step(holding: Holding, at: Vec2) -> bool {
    holding
        .front_step()
        .is_some_and(|step| step.distance(at) <= BOUGHT_WITHIN)
}

/// The till `holding` is bought into and sold back out of.
fn coffer(holding: Holding) -> Option<Till> {
    rareicon_world::treasury::coffer_of(holding).map(Till::of_coffer)
}

/// What `owner`, standing at `at`, bought of `holding`, if they could:
/// offered for sale, held by nobody, while they hold nothing of its kind,
/// from its front step, for its price out of their purse into its coffer.
fn buy<'a>(
    holding: Holding,
    owner: u64,
    at: Vec2,
    purse: &mut Purse,
    purses: &mut Purses,
    mut held: impl Iterator<Item = &'a Deed>,
) -> Option<Deed> {
    let cost = u64::from(holding.price());
    let free = held.all(|deed| {
        deed.holding != holding && !(deed.holder == owner && deed.holding.same_kind(holding))
    });
    let till = coffer(holding)?;
    if !holding.for_sale() || !free || !at_the_step(holding, at) || !purse.pay(cost) {
        return None;
    }
    purses.pay_in(till, cost);
    Some(Deed {
        holding,
        holder: owner,
    })
}

/// Whether `deed` is sold back by `owner`, standing at `at`: theirs, from its
/// front step, a house with nothing they set down left in it, to a coffer
/// that can pay for it. What it fetches goes into their purse.
fn sell<'a>(
    deed: &Deed,
    owner: u64,
    at: Vec2,
    purse: &mut Purse,
    purses: &mut Purses,
    laid: impl IntoIterator<Item = &'a Laid>,
) -> bool {
    let left_in = deed.house().is_some_and(|house| {
        laid.into_iter().any(|laid| {
            laid.owner == owner
                && house_at(laid.vessel.middle()).is_some_and(|there| there.id == house)
        })
    });
    if deed.holder != owner || !at_the_step(deed.holding, at) || left_in {
        return false;
    }
    let fetches = u64::from(deed.holding.sale_price());
    let Some(till) = coffer(deed.holding) else {
        return false;
    };
    if !purses.pay_out(till, fetches) {
        return false;
    }
    purse.take(fetches);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::items::item;
    use rareicon_world::structures::Storey;
    use rareicon_world::vessel::Vessel;

    fn purse(copper: u32) -> Purse {
        Purse(u64::from(copper))
    }

    fn coins(purse: &Purse) -> u64 {
        purse.0
    }

    /// A house for sale goes to the first who pays its price at its front
    /// step, and to nobody short of coin, far off, or holding one already.
    #[test]
    fn a_house_for_sale_is_bought_at_its_step_for_its_price() {
        let mut sale = rareicon_world::homes::for_sale();
        let house = Holding::House(sale.next().unwrap().id);
        let other = Holding::House(sale.next().unwrap().id);
        let cost = house.price();
        let step = house.front_step().unwrap();
        let none = std::iter::empty;
        let mut purses = Purses::default();
        let treasury = coffer(house).expect("its town's treasury");
        let had = purses.coins(treasury);

        assert!(buy(house, 7, step, &mut purse(cost - 1), &mut purses, none()).is_none());
        let mut bag = purse(cost + 5);
        let far = step + Vec2::X * 400.0;
        assert!(buy(house, 7, far, &mut bag, &mut purses, none()).is_none());

        let deed = buy(house, 7, step, &mut bag, &mut purses, none()).expect("bought");
        assert_eq!(
            deed,
            Deed {
                holding: house,
                holder: 7
            }
        );
        assert_eq!(coins(&bag), 5);
        assert_eq!(
            purses.coins(treasury),
            had + u64::from(cost),
            "paid to the town"
        );

        let mut rich = Purse(u64::MAX / 2);
        assert!(
            buy(house, 8, step, &mut rich, &mut purses, [&deed].into_iter()).is_none(),
            "sold"
        );
        let other_step = other.front_step().unwrap();
        let again = buy(
            other,
            7,
            other_step,
            &mut rich,
            &mut purses,
            [&deed].into_iter(),
        );
        assert!(again.is_none(), "one each");
        assert!(
            buy(
                other,
                8,
                other_step,
                &mut rich,
                &mut purses,
                [&deed].into_iter()
            )
            .is_some()
        );
    }

    /// A town's charter is bought at its named lot's step, beside a house:
    /// one of each kind, not two of one.
    #[test]
    fn a_towns_charter_is_bought_beside_a_house() {
        let town = Holding::Town(rareicon_world::charters::for_sale().next().expect("a town"));
        let house = Holding::House(rareicon_world::homes::for_sale().next().unwrap().id);
        let home = Deed {
            holding: house,
            holder: 7,
        };
        let step = town.front_step().unwrap();
        let mut purses = Purses::default();
        let faction = coffer(town).expect("its faction's coffer");
        let mut rich = purse(town.price() + 10);
        let charter =
            buy(town, 7, step, &mut rich, &mut purses, [&home].into_iter()).expect("bought");
        assert_eq!(coins(&rich), 10);
        let mut more = purse(town.price());
        let held = [&home, &charter];
        assert!(
            buy(town, 8, step, &mut more, &mut purses, held.into_iter()).is_none(),
            "sold"
        );
        assert_eq!(purses.coins(faction), u64::from(town.price()));
        assert!(sell(
            &charter,
            7,
            step,
            &mut Purse::default(),
            &mut purses,
            []
        ));
        assert_eq!(
            purses.coins(faction),
            u64::from(town.price() - town.sale_price())
        );
    }

    /// A house is sold back by its holder alone, at its step, once nothing
    /// they set down is left in it, for what the town gives out of a
    /// treasury that has it.
    #[test]
    fn a_house_is_sold_back_by_its_holder_for_what_the_town_gives() {
        let found = rareicon_world::homes::for_sale().next().unwrap();
        let house = Holding::House(found.id);
        let step = house.front_step().unwrap();
        let deed = Deed {
            holding: house,
            holder: 7,
        };
        let mut bag = Purse::default();
        let mut purses = Purses::default();
        let treasury = coffer(house).expect("its town's treasury");
        let fetches = u64::from(house.sale_price());
        let had = purses.coins(treasury);
        assert!(purses.pay_out(treasury, had), "a treasury spent");
        assert!(
            !sell(&deed, 7, step, &mut bag, &mut purses, []),
            "not funded"
        );
        purses.pay_in(treasury, fetches);
        assert!(
            !sell(&deed, 8, step, &mut bag, &mut purses, []),
            "not theirs"
        );
        assert!(
            !sell(&deed, 7, step + Vec2::X * 400.0, &mut bag, &mut purses, []),
            "far off"
        );
        let inside = found.origin() + Vec2::splat(rareicon_world::TILE_SIZE as f32 * 1.5);
        let barrel = Laid {
            vessel: Vessel::at(inside, Storey::GROUND),
            item: item::BARREL,
            owner: 7,
        };
        assert!(
            !sell(&deed, 7, step, &mut bag, &mut purses, [&barrel]),
            "a barrel left in"
        );
        assert!(sell(&deed, 7, step, &mut bag, &mut purses, []));
        assert_eq!(coins(&bag), fetches);
        assert_eq!(purses.coins(treasury), 0);
    }

    /// A deed spawned by any means is kept by what it is to and makes a
    /// house's barrels its holder's; despawned, both are undone.
    #[test]
    fn a_deed_granted_or_given_up_carries_its_house_with_it() {
        let mut app = App::new();
        app.init_resource::<Beds>()
            .init_resource::<Holdings>()
            .add_observer(granted)
            .add_observer(given_up);
        let house = rareicon_world::homes::for_sale().next().unwrap().id;
        let holding = Holding::House(house);
        let deed = app.world_mut().spawn(Deed { holding, holder: 7 }).id();
        app.update();
        assert_eq!(app.world().resource::<Holdings>().of(holding), Some(deed));
        assert!(app.world().resource::<Beds>().holder_of(house) == Some(7));
        app.world_mut().despawn(deed);
        app.update();
        assert_eq!(app.world().resource::<Holdings>().of(holding), None);
        assert!(app.world().resource::<Beds>().holder_of(house).is_none());
    }

    #[test]
    fn a_deed_to_a_cart_keeps_its_bed_for_its_holder_until_given_up() {
        use rareicon_world::transport::cart::CartId;
        let mut app = App::new();
        app.init_resource::<Beds>()
            .init_resource::<Holdings>()
            .add_observer(granted)
            .add_observer(given_up);
        let cart = CartId(0);
        let holding = Holding::Cart(cart);
        assert!(!holding.for_sale(), "nothing sells a cart yet");
        let deed = app.world_mut().spawn(Deed { holding, holder: 7 }).id();
        app.update();
        assert_eq!(app.world().resource::<Holdings>().of(holding), Some(deed));
        let beds = app.world().resource::<Beds>();
        assert!(beds.cart_opens_for(cart, 7) && !beds.cart_opens_for(cart, 8));
        app.world_mut().despawn(deed);
        app.update();
        assert!(app.world().resource::<Beds>().cart_opens_for(cart, 8));
    }

    /// A house's doors admit its holder alone while its deed is held, as both
    /// ends dress it, and anyone once it is given up.
    #[test]
    fn a_held_house_admits_its_holder_alone() {
        use rareicon_world::access::{Access, Bearer};
        use rareicon_world::estate::{LotRef, Style, Town};
        use rareicon_world::settlement::{Building, RowId};
        use rareicon_world::structures::Side;
        let mut app = App::new();
        app.add_systems(Update, rareicon_world::deed::held);
        let building = app
            .world_mut()
            .spawn((
                Building {
                    id: RowId::of("cottage"),
                    house: 3,
                    lot: LotRef {
                        town: Town::Row(RowId::of("long-field-village")),
                        lot: 0,
                    },
                    corner: IVec2::ZERO,
                    size: IVec2::new(4, 4),
                    storeys: 1,
                    facing: Side::South,
                    style: Style::ROW,
                },
                Access::Open,
            ))
            .id();
        let admits = |app: &App, player: u64| {
            app.world().get::<Access>(building).unwrap().admits(Bearer {
                player: Some(player),
                keys: &[],
            })
        };
        app.update();
        assert!(admits(&app, 8));
        let deed = app
            .world_mut()
            .spawn(Deed {
                holding: Holding::House(3),
                holder: 7,
            })
            .id();
        app.update();
        assert!(admits(&app, 7) && !admits(&app, 8));
        app.world_mut().despawn(deed);
        app.update();
        assert!(admits(&app, 8));
    }

    /// A held house's doors are shut to all but its holder, and let go of
    /// when its deed is.
    #[test]
    fn a_held_houses_doors_are_its_holders() {
        use rareicon_world::access::DoorState;
        use rareicon_world::great_doors::{DoorId, Hung};
        use rareicon_world::structures::Side;
        let mut app = App::new();
        app.add_systems(Update, hold_doors);
        let hung = Hung {
            storey: 0,
            tile: IVec2::new(40, 40),
            along_x: true,
        };
        app.world_mut().spawn(Door {
            house: 3,
            hung,
            storey: 0,
            tile: IVec2::ZERO,
            side: Side::South,
            state: DoorState::Open,
        });
        let holder = |app: &mut App| {
            app.world_mut()
                .query::<&DoorOpen>()
                .iter(app.world())
                .find(|door| door.door == DoorId::House(hung))
                .map(|door| door.holder)
        };
        app.update();
        assert_eq!(holder(&mut app), None, "nobody holds it");
        let deed = app
            .world_mut()
            .spawn(Deed {
                holding: Holding::House(3),
                holder: 7,
            })
            .id();
        app.update();
        assert_eq!(holder(&mut app), Some(Some(7)));
        app.world_mut().despawn(deed);
        app.update();
        assert_eq!(holder(&mut app), None, "let go");
    }
}
