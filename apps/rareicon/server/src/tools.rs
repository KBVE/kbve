//! What a body works with in hand: the tool a deed asks, the sword it fights
//! with or the wand it casts from, worn by every blow struck and every cast
//! made with it until it breaks, a player's and a villager's alike. A
//! villager's tools are its workplace's: taken up from its stores for the
//! work at hand and put back when its body goes, so a place streaming out
//! loses none. See `docs/plans/rareicon-trades`.

use std::sync::atomic::{AtomicI32, Ordering};

use bevy::prelude::*;
use mmorpg_net::dim2::{Deed, Held, Wearing};
use rareicon_world::WorldTime;
use rareicon_world::items::{Item, ItemKey, Slot, Struck as Blow, Wardrobe};
use rareicon_world::structures::House;

use crate::stow::Beds;
use crate::villagers::Lives;

/// A blow that counted or a cast made by `body`: whatever its `hand` holds
/// wears by one use.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Struck {
    pub body: Entity,
    pub hand: Slot,
}

impl Struck {
    /// A blow of `deed` by `body`, which wears something only for a deed
    /// done with a tool.
    pub(crate) fn of(body: Entity, deed: Deed) -> Option<Struck> {
        Some(Struck {
            body,
            hand: Held::hand(deed)?,
        })
    }

    /// [`Self::of`] by a hand with `care`, the chance a blow wears nothing.
    pub(crate) fn careful(body: Entity, deed: Deed, care: f32) -> Option<Struck> {
        static BLOWS: AtomicI32 = AtomicI32::new(0);
        let nth = BLOWS.fetch_add(1, Ordering::Relaxed);
        let roll = rareicon_world::noise::unit(rareicon_world::noise::hash(IVec2::new(nth, 8123)));
        (roll >= care).then(|| Self::of(body, deed)).flatten()
    }
}

pub struct ToolPlugin;

impl Plugin for ToolPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Struck>()
            .add_observer(put_down)
            .add_systems(Update, wear);
    }
}

/// The row of the tool `deed` is done with, which a player holds for it.
pub(crate) fn tool_for(deed: Deed) -> Option<ItemKey> {
    thread_local! {
        static FOUND: std::cell::RefCell<Vec<(Deed, Option<ItemKey>)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    if let Some(found) = FOUND.with_borrow(|found| {
        found
            .iter()
            .find(|(asked, _)| *asked == deed)
            .map(|(_, tool)| *tool)
    }) {
        return found;
    }
    let tool = Held::hand(deed).and_then(|_| {
        rareicon_world::items::tools()
            .iter()
            .find(|(_, garb)| Held::of(&Wardrobe::of(vec![*garb])).suits(deed))
            .map(|(key, _)| *key)
    });
    FOUND.with_borrow_mut(|found| found.push((deed, tool)));
    tool
}

/// What the pick in `wearing`'s hand adds to a blow at stone.
pub(crate) fn bite(wearing: Option<&Wearing>) -> u32 {
    wearing
        .and_then(|wearing| wearing.0.get(Slot::Pick))
        .map_or(0, |pick| pick.bite())
}

/// Whether `wearing` has the tool for `deed` in hand, or `deed` takes none.
pub(crate) fn holds_tool(wearing: &Wearing, deed: Deed) -> bool {
    Held::of(&wearing.0).suits(deed)
}

/// The deed the worker of `house` needs a tool for: what a gatherer takes
/// from the land, or a farm's sowing.
pub(crate) fn wanted_by(house: &House) -> Option<Deed> {
    if let Some(gathers) = rareicon_world::make::gatherer_of(house) {
        return Some(crate::gather::deed_of(gathers));
    }
    rareicon_world::farming::farms(house).then_some(Deed::Till)
}

/// `blows` of `deed` struck by the clock with the tool kept in `house`'s
/// stores, as by its worker nobody is near: worn as a blow by hand wears it,
/// and gone if it breaks. How many were struck before it broke: none with
/// no tool there, all of them for a deed that takes none.
pub(crate) fn wear_in_store(
    beds: &mut Beds,
    house: &House,
    deed: Deed,
    blows: u32,
    now: WorldTime,
) -> u32 {
    let Some(hand) = Held::hand(deed) else {
        return blows;
    };
    let Some(Item::Garb(tool)) = tool_for(deed).and_then(|tool| beds.take_one(house, tool, now))
    else {
        return 0;
    };
    let mut hands = Wardrobe::default();
    hands.put_on(tool, now);
    for struck in 0..blows {
        if let Blow::Broke(_) = hands.strike(hand, now) {
            return struck + 1;
        }
    }
    if let Some(left) = hands.take_off_at(hand, now) {
        beds.put_back(house, Item::Garb(left));
    }
    blows
}

/// A body `wearing` made ready for `deed`: the tool already in hand, or
/// taken out of `house`'s stores and whatever was in that hand put back.
/// Whether it has one now.
pub(crate) fn take_up(
    beds: &mut Beds,
    house: &House,
    wearing: &mut Wearing,
    deed: Deed,
    now: WorldTime,
) -> bool {
    if holds_tool(wearing, deed) {
        return true;
    }
    let Some(Item::Garb(tool)) = tool_for(deed).and_then(|tool| beds.take_one(house, tool, now))
    else {
        return false;
    };
    if let Some(was) = wearing.0.put_on(tool, now) {
        beds.put_back(house, Item::Garb(was));
    }
    true
}

/// Each blow wears what it was struck with, and one worn through breaks and
/// is gone from the hand.
fn wear(
    hours: Option<Res<crate::hours::Hours>>,
    mut struck: MessageReader<Struck>,
    mut bodies: Query<&mut Wearing>,
) {
    let now = crate::combat::now_of(hours.as_deref());
    for blow in struck.read() {
        let Ok(mut wearing) = bodies.get_mut(blow.body) else {
            continue;
        };
        match wearing.bypass_change_detection().0.strike(blow.hand, now) {
            Blow::Bare | Blow::Wore(false) => {}
            Blow::Wore(true) | Blow::Broke(_) => wearing.set_changed(),
        }
    }
}

/// A villager's tools gone back into its workplace's stores as its body
/// goes: they are the house's, not the body's.
fn put_down(
    gone: On<Remove<Lives>>,
    hours: Option<Res<crate::hours::Hours>>,
    bodies: Query<(&Lives, &Wearing)>,
    mut beds: ResMut<Beds>,
) {
    let Ok((lives, wearing)) = bodies.get(gone.entity) else {
        return;
    };
    let now = crate::combat::now_of(hours.as_deref());
    give_back(lives, wearing, &mut beds, now);
}

/// Every villager's tools back in their stores as the process leaves: an
/// exit removes no `Lives`, and the sweep after this keeps what it finds.
#[cfg(feature = "sqlite")]
pub(crate) fn put_all_down(bodies: &Query<(&Lives, &Wearing)>, beds: &mut Beds, now: WorldTime) {
    for (lives, wearing) in bodies {
        give_back(lives, wearing, beds, now);
    }
}

fn give_back(lives: &Lives, wearing: &Wearing, beds: &mut Beds, now: WorldTime) {
    let Some(house) = lives
        .0
        .station
        .and_then(|station| rareicon_world::structures::house_at(station.at))
    else {
        return;
    };
    for mut garb in wearing.0.kit.iter().copied().filter(|garb| garb.is_tool()) {
        garb.settle(rareicon_world::wear::Where::Worn, now);
        beds.put_back(&house, Item::Garb(garb));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rareicon_world::items::{AXE, Garb, WOODEN};
    use rareicon_world::wear::{Stamp, Where};

    /// What `garb` has left of it, in hand at the clock's start.
    pub(crate) fn uses_left(garb: Garb) -> u32 {
        let now = WorldTime::default();
        let wear = garb.wear();
        ((wear.life - garb.worn_at(Where::Worn, now)) / wear.per_use).round() as u32
    }

    /// `garb` with only `left` uses left in it.
    pub(crate) fn nearly_through(garb: Garb, left: u32) -> Garb {
        let wear = garb.wear();
        Garb {
            worn: Stamp {
                milli: ((wear.life - wear.per_use * left as f32) * 1000.0) as u32,
                since: 0,
            },
            ..garb
        }
    }

    /// All care spares every blow, none spares none.
    #[test]
    fn a_careful_hand_spares_its_tool() {
        let body = Entity::PLACEHOLDER;
        assert!(Struck::careful(body, Deed::Chop, 0.0).is_some());
        assert!(Struck::careful(body, Deed::Chop, 1.1).is_none());
    }

    /// A blow told as struck wears the striker's axe, whoever they are, and
    /// the last it has in it breaks it out of their hand.
    #[test]
    fn a_blow_wears_the_strikers_tool_until_it_breaks() {
        let axe = Garb::new(Slot::Axe, AXE, WOODEN);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Beds>()
            .add_plugins(ToolPlugin);
        let body = app
            .world_mut()
            .spawn(Wearing(Wardrobe::of(vec![nearly_through(axe, 2)])))
            .id();
        let strike = |app: &mut App| {
            app.world_mut()
                .write_message(Struck::of(body, Deed::Chop).unwrap());
            app.update();
        };
        strike(&mut app);
        let worn = app.world().get::<Wearing>(body).unwrap();
        assert_eq!(worn.0.get(Slot::Axe).map(uses_left), Some(1));
        strike(&mut app);
        assert!(
            !holds_tool(app.world().get::<Wearing>(body).unwrap(), Deed::Chop),
            "a broken axe still fells"
        );
    }

    /// Work done by the clock wears the tool in the house's stores as blows
    /// by hand would, and breaks it short of what it was asked.
    #[test]
    fn a_tool_in_store_wears_by_the_clocks_blows() {
        let house = rareicon_world::structures::houses()
            .find(|house| !rareicon_world::make::stores_of(house).is_empty())
            .expect("a house with stores");
        let now = WorldTime::from_days(3.0);
        let axe = tool_for(Deed::Chop).expect("an axe row");
        let mut beds = Beds::default();
        while beds.take_one(&house, axe, now).is_some() {}
        assert_eq!(wear_in_store(&mut beds, &house, Deed::Chop, 5, now), 0);
        beds.put_in_house(&house, axe, 1, now);
        assert_eq!(wear_in_store(&mut beds, &house, Deed::Chop, 5, now), 5);
        let lasts = Garb::new(Slot::Axe, AXE, WOODEN).wear().life as u32;
        assert_eq!(
            wear_in_store(&mut beds, &house, Deed::Chop, lasts, now),
            lasts - 5,
            "broke past its last blow"
        );
        assert!(
            beds.take_one(&house, axe, now).is_none(),
            "a broken axe kept"
        );
        assert_eq!(wear_in_store(&mut beds, &house, Deed::Harvest, 3, now), 3);
    }
}
