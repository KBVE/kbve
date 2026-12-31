//! A player setting a vessel down out of their bag: a barrel, which is
//! theirs from then on, empty, and shut to everyone else until its latch is
//! picked, and taken back up into the bag once emptied.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::PlayerId;
use mmorpg_net::dim2::{Companion, Driven, Position, SetDown, Storey, TakeUp};
use rareicon_world::deed::Deed;
use rareicon_world::items::{Item, Pack, Stack};
use rareicon_world::vessel::{Laid, Vessel, may_set_down, reaches_in, set_down_as};

use crate::pack::Carrying;
use crate::stow::Beds;

pub struct SetDownPlugin;

impl Plugin for SetDownPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(replicate)
            .add_systems(FixedUpdate, (hear_set_downs, hear_take_ups));
    }
}

fn replicate(laid: On<Add<Laid>>, mut commands: Commands) {
    commands
        .entity(laid.entity)
        .insert(Replicate::to_clients(NetworkTarget::All));
}

/// The body a player drives, their own or a companion's: who drives it,
/// whose it is, where, on what floor, and what it carries. A companion's
/// barrel is its owner's, as anything it loads into a store is.
type Setter = (
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    Option<&'static Storey>,
    &'static mut Carrying,
);

/// The body `link` drives: whose it is, where, on what floor, and its bag.
fn driven<'a>(
    bodies: &'a mut Query<Setter, With<Driven>>,
    link: Entity,
) -> Option<(u64, Vec2, Storey, Mut<'a, Carrying>)> {
    let (_, id, companion, at, storey, bag) =
        bodies.iter_mut().find(|(owner, ..)| owner.owner == link)?;
    let player = companion
        .map(|companion| companion.owner.0)
        .or(id.map(|id| id.0))?;
    let storey = storey
        .copied()
        .unwrap_or_else(|| rareicon_world::structures::storey_at(at.0));
    Some((player, at.0, storey, bag))
}

fn hear_set_downs(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<SetDown>)>,
    mut bodies: Query<Setter, With<Driven>>,
    laid: Query<&Laid>,
    deeds: Query<&Deed>,
    mut beds: ResMut<Beds>,
) {
    for (link, mut receiver) in &mut links {
        for ask in receiver.receive() {
            let Some((player, at, storey, mut bag)) = driven(&mut bodies, link) else {
                continue;
            };
            let fits = may_set_down(ask.at, storey, at, player, deeds, laid);
            if let Some(laid) = set_down(ask, fits, storey, player, &mut bag.0, &mut beds) {
                commands.spawn(laid);
            }
        }
    }
}

fn hear_take_ups(
    mut commands: Commands,
    mut links: Query<(Entity, &mut MessageReceiver<TakeUp>)>,
    mut bodies: Query<Setter, With<Driven>>,
    laid: Query<(Entity, &Laid)>,
    mut beds: ResMut<Beds>,
) {
    for (link, mut receiver) in &mut links {
        for TakeUp(vessel) in receiver.receive() {
            let Some((player, at, storey, mut bag)) = driven(&mut bodies, link) else {
                continue;
            };
            let Some((entity, laid)) = laid.iter().find(|(_, laid)| laid.vessel == vessel) else {
                continue;
            };
            if reaches_in(vessel, at, storey) && take_up(laid, player, &mut bag.0, &mut beds) {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// Whether `laid` goes back into `owner`'s bag: theirs, empty, and with room
/// for it.
fn take_up(laid: &Laid, owner: u64, bag: &mut Pack<Stack>, beds: &mut Beds) -> bool {
    let back = Stack::new(Item::Thing(laid.item), 1);
    laid.owner == owner && bag.fits(&back) && beds.take_up(laid.vessel, owner) && bag.take_in(back)
}

/// What `ask` set down, if `fits` says the spot will take it and the square
/// holds a vessel. One of it leaves the bag.
fn set_down(
    ask: SetDown,
    fits: bool,
    storey: Storey,
    owner: u64,
    bag: &mut Pack<Stack>,
    beds: &mut Beds,
) -> Option<Laid> {
    if !fits {
        return None;
    }
    let held = bag.slots.get(usize::from(ask.square)).copied().flatten()?;
    let Item::Thing(item) = held.item else {
        return None;
    };
    let (_, squares) = set_down_as(item)?;
    let vessel = Vessel::at(ask.at, storey);
    if !beds.set_down(vessel, owner, squares) {
        return None;
    }
    bag.spend_one(|stack| stack.item == held.item);
    Some(Laid {
        vessel,
        item,
        owner,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rareicon_world::items::item;

    fn barrel() -> Stack {
        Stack::new(Item::Thing(item::BARREL), 1)
    }

    /// A barrel in the bag is set down where asked, inside its setter's own
    /// house and nowhere else, theirs and empty, and leaves the bag; not
    /// twice on one spot, nor out of reach, nor from a square holding
    /// something else.
    #[test]
    fn a_barrel_is_set_down_only_in_its_setters_home() {
        let house = rareicon_world::homes::for_sale()
            .next()
            .expect("a house for sale");
        let home = Deed {
            holding: rareicon_world::deed::Holding::House(house.id),
            holder: 7,
        };
        let tile = rareicon_world::TILE_SIZE as f32;
        let fits = |at: Vec2, owner: u64, deeds: &[Deed], laid: &[Laid]| {
            may_set_down(at, Storey::GROUND, at, owner, deeds, laid)
        };
        let size = house.plan.size();
        let at = (0..size.y)
            .flat_map(|y| (0..size.x).map(move |x| IVec2::new(x, y)))
            .map(|step| ((house.corner + step).as_vec2() + Vec2::splat(0.5)) * tile)
            .find(|at| fits(*at, 7, &[home], &[]))
            .expect("room for a barrel at home");
        assert!(!fits(at, 8, &[home], &[]), "someone else's house");
        assert!(!fits(at, 7, &[], &[]), "a house nobody bought");
        let step = rareicon_world::homes::front_step(&house);
        assert!(!fits(step, 7, &[home], &[]), "out of doors");
        let far = may_set_down(at, Storey::GROUND, at + Vec2::X * 400.0, 7, &[home], &[]);
        assert!(!far, "out of reach");

        let mut beds = Beds::default();
        let mut bag = Pack::of(4);
        bag.slots[0] = Some(barrel());
        let ask = SetDown { square: 0, at };
        let laid = set_down(ask, true, Storey::GROUND, 7, &mut bag, &mut beds).expect("set down");
        assert_eq!((laid.owner, laid.item), (7, item::BARREL));
        assert_eq!(bag.count(|held| held.item == barrel().item), 0);
        assert!(beds.opens_for(laid.vessel, 7) && !beds.opens_for(laid.vessel, 8));
        assert!(!fits(at, 7, &[home], &[laid]), "two on one spot");
        assert!(set_down(ask, true, Storey::GROUND, 7, &mut bag, &mut beds).is_none());
        let empty = SetDown { square: 3, at };
        assert!(set_down(empty, true, Storey::GROUND, 7, &mut bag, &mut beds).is_none());
    }

    /// A stall goes down as a barrel does, and is its setter's to stock.
    #[test]
    fn a_stall_is_set_down_and_stocked_only_by_its_setter() {
        let mut beds = Beds::default();
        let mut bag = Pack::of(4);
        bag.slots[0] = Some(Stack::new(Item::Thing(item::MARKET_STALL), 1));
        let at = Vec2::new(8.0, 8.0) * rareicon_world::TILE_SIZE as f32;
        let ask = SetDown { square: 0, at };
        let laid = set_down(ask, true, Storey::GROUND, 7, &mut bag, &mut beds).expect("set down");
        assert!(laid.sells() && bag.used() == 0);
        assert!(beds.opens_for(laid.vessel, 7) && !beds.opens_for(laid.vessel, 8));
        assert!(beds.put_in(laid.vessel, Stack::new(Item::Thing(item::COIN), 1)));
    }

    /// A companion being driven sets a barrel down out of its own bag, in its
    /// owner's name, as the client offers it to: the player's own body,
    /// standing elsewhere undriven, is not the one asked.
    #[test]
    fn a_driven_companion_sets_down_in_its_owners_name() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        let link = app.world_mut().spawn_empty().id();
        let controlled = || ControlledBy {
            owner: link,
            lifetime: Default::default(),
        };
        app.world_mut().spawn((
            controlled(),
            PlayerId(7),
            Position(Vec2::ZERO),
            Carrying::default(),
        ));
        let mut bag = Carrying::default();
        bag.0.slots[0] = Some(barrel());
        let at = Vec2::new(40.0, 0.0);
        app.world_mut().spawn((
            controlled(),
            Companion {
                owner: PlayerId(7),
                slot: 1,
            },
            Driven,
            Position(at),
            Storey::GROUND,
            bag,
        ));
        let found = app
            .world_mut()
            .run_system_once(move |mut bodies: Query<Setter, With<Driven>>| {
                driven(&mut bodies, link)
                    .map(|(player, at, storey, bag)| (player, at, storey, bag.0.slots[0].is_some()))
            })
            .unwrap();
        assert_eq!(found, Some((7, at, Storey::GROUND, true)));
    }

    /// Only its setter takes it back up, and only once it is empty; it goes
    /// back into their bag and its spot is free again.
    #[test]
    fn an_empty_barrel_is_taken_back_up_by_its_setter() {
        let from = Vec2::new(8.0, 8.0) * rareicon_world::TILE_SIZE as f32;
        let mut beds = Beds::default();
        let mut bag = Pack::of(4);
        bag.slots[0] = Some(barrel());
        let ask = SetDown {
            square: 0,
            at: from + Vec2::X * 16.0,
        };
        let laid = set_down(ask, true, Storey::GROUND, 7, &mut bag, &mut beds).unwrap();
        assert!(
            !take_up(&laid, 8, &mut Pack::of(4), &mut beds),
            "not theirs"
        );
        assert!(beds.put_in(laid.vessel, Stack::new(Item::Thing(item::COIN), 1)));
        assert!(!take_up(&laid, 7, &mut bag, &mut beds), "not empty");
        beds.empty(laid.vessel);
        assert!(take_up(&laid, 7, &mut bag, &mut beds));
        assert_eq!(bag.count(|held| held.item == barrel().item), 1);
        assert!(beds.set_down(laid.vessel, 8, 12), "its spot is free");
    }
}
