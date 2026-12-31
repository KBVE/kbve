//! The bag. [`Bag`] is per body; [`Carried`] finds the one the keys are in.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use kbve_i18n::I18n;

use crate::actor::attire::Garb;
use crate::actor::drink::Drink;
use crate::actor::player::Player;
use crate::actor::spell::Spell;
use crate::scenery::flora::FLOWERS;
use crate::scenery::harvest::Harvest;
use crate::scenery::spoils::Material;

use rareicon_world::WorldTime;
pub use rareicon_world::items::BAG_SLOTS;
use rareicon_world::items::{Heap, Pack};
use rareicon_world::wear::{Stamp, Where};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stack {
    Flower {
        species: usize,
        count: u16,
        worn: Stamp,
    },
    Material {
        what: Material,
        count: u16,
        worn: Stamp,
    },
    Garb(Garb),
    /// Consumed by casting; see [`Bag::spend`].
    Rune {
        spell: Spell,
        count: u16,
    },
    /// Whether it stacks is the drink's own answer ([`Drink::stacks`]).
    ///
    /// [`Drink::stacks`]: crate::actor::drink::Drink::stacks
    Drink {
        what: Drink,
        count: u16,
    },
    /// A row this client has no art of its own for, such as a lockpick: one
    /// the server put in the bag must still have a square to land in.
    Tool {
        key: rareicon_world::items::ItemKey,
        count: u16,
        worn: Stamp,
    },
}

impl Stack {
    /// Owned `String`: a garment's name is assembled from its numbers.
    pub fn name(&self) -> String {
        match self {
            Stack::Garb(garb) => garb.name(),
            Stack::Flower { species, .. } => FLOWERS[*species].name().to_string(),
            Stack::Rune { spell, .. } => spell.rune_name().to_string(),
            Stack::Material { what, .. } => what.name().to_string(),
            Stack::Drink { what, .. } => what.name().to_string(),
            Stack::Tool { key, .. } => rareicon_world::items::get(*key).name.clone(),
        }
    }

    /// Ignores count, so asking for "a bottle" finds a square of three.
    pub fn same_thing(&self, other: &Stack) -> bool {
        match (self, other) {
            (Stack::Garb(one), Stack::Garb(two)) => one == two,
            (Stack::Flower { species: one, .. }, Stack::Flower { species: two, .. }) => one == two,
            (Stack::Rune { spell: one, .. }, Stack::Rune { spell: two, .. }) => one == two,
            (Stack::Drink { what: one, .. }, Stack::Drink { what: two, .. }) => one == two,
            (Stack::Material { what: one, .. }, Stack::Material { what: two, .. }) => one == two,
            (Stack::Tool { key: one, .. }, Stack::Tool { key: two, .. }) => one == two,
            _ => false,
        }
    }

    /// What it had worn when last settled, shared by the square; a rune, a
    /// drink or a garment's own is not the square's.
    pub fn worn(&self) -> Stamp {
        match self {
            Stack::Flower { worn, .. }
            | Stack::Material { worn, .. }
            | Stack::Tool { worn, .. } => *worn,
            Stack::Garb(_) | Stack::Rune { .. } | Stack::Drink { .. } => Stamp::NEW,
        }
    }

    pub fn count(&self) -> u16 {
        match self {
            Stack::Garb(_) => 1,
            Stack::Flower { count, .. }
            | Stack::Rune { count, .. }
            | Stack::Drink { count, .. }
            | Stack::Material { count, .. }
            | Stack::Tool { count, .. } => *count,
        }
    }
}

/// A body's bag: the world crate's [`Pack`], over this game's own stacks, so
/// it stacks and spends by the rule the server's bags keep.
#[derive(Component, Debug, Default, Deref, DerefMut)]
pub struct Bag(pub Pack<Stack>);

impl Heap for Stack {
    fn same_thing(&self, other: &Self) -> bool {
        Stack::same_thing(self, other)
    }

    fn stacks(&self) -> bool {
        match self {
            Stack::Flower { .. } | Stack::Material { .. } | Stack::Rune { .. } => true,
            Stack::Drink { what, .. } => what.stacks(),
            Stack::Garb(_) => false,
            Stack::Tool { key, .. } => rareicon_world::items::stacks(*key),
        }
    }

    fn count(&self) -> u16 {
        Stack::count(self)
    }

    fn set_count(&mut self, to: u16) {
        match self {
            Stack::Garb(_) => {}
            Stack::Flower { count, .. }
            | Stack::Rune { count, .. }
            | Stack::Drink { count, .. }
            | Stack::Material { count, .. }
            | Stack::Tool { count, .. } => *count = to,
        }
    }

    fn max_stack(&self) -> u16 {
        rareicon_world::items::Stack::from(*self).max_stack()
    }

    fn join(&mut self, other: &Self, more: u16) {
        let count = self.count();
        if let Stack::Flower { worn, .. }
        | Stack::Material { worn, .. }
        | Stack::Tool { worn, .. } = self
        {
            *worn = worn.merge(count, other.worn(), more);
        }
        self.set_count(count + more);
    }

    fn worn_in(&self) -> Option<rareicon_world::items::Slot> {
        match self {
            Stack::Garb(garb) => Some(garb.slot.into()),
            _ => None,
        }
    }
}

impl Bag {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub fn held(&self, what: Material) -> u16 {
        self.count(|stack| matches!(stack, Stack::Material { what: held, .. } if *held == what))
    }

    pub fn runes(&self, spell: Spell) -> u16 {
        self.count(|stack| matches!(stack, Stack::Rune { spell: held, .. } if *held == spell))
    }

    /// The square is cleared when its last one goes.
    pub fn spend(&mut self, spell: Spell) -> bool {
        self.spend_one(|stack| matches!(stack, Stack::Rune { spell: held, .. } if *held == spell))
    }

    /// The first found. `drink::administer` asks again on arrival, since the bag
    /// can empty in between.
    pub fn carrying_drink(&self) -> Option<Drink> {
        self.slots.iter().flatten().find_map(|held| match held {
            Stack::Drink { what, count } if *count > 0 && what.restores().health > 0 => Some(*what),
            _ => None,
        })
    }
}

/// One `SystemParam` so the day a spoil goes to whoever swung, one place changes.
/// Missing is ordinary (mid-swap, or a test with no body): callers drop the
/// pick-up rather than panic.
#[derive(SystemParam)]
pub struct Carried<'w, 's> {
    bags: Query<'w, 's, (Entity, &'static mut Bag), With<Player>>,
}

impl Carried<'_, '_> {
    /// A panel needs this: swapping bearer swaps in an untouched component that
    /// does not read as changed.
    pub fn who(&self) -> Option<Entity> {
        self.bags.single().ok().map(|(who, _)| who)
    }

    pub fn get(&self) -> Option<&Bag> {
        self.bags.single().ok().map(|(_, bag)| bag)
    }

    pub fn get_mut(&mut self) -> Option<Mut<'_, Bag>> {
        self.bags.single_mut().ok().map(|(_, bag)| bag)
    }

    /// Goes through the mutable query as that is the only borrow; it does not mark the bag.
    pub fn changed(&mut self) -> bool {
        self.bags
            .single_mut()
            .is_ok_and(|(_, bag)| bag.is_changed())
    }
}

pub struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        // After `spawn_player`: the bag is a component on the body.
        app.add_message::<Give>().add_systems(
            Update,
            (
                // Online the server pays for a flower; see `net::pay`.
                pocket_what_is_picked.run_if(not(resource_exists::<crate::net::Online>)),
                // Online the server hands out the kit, in the bag it sends.
                pack_the_kit.run_if(not(resource_exists::<crate::net::Online>)),
                hand_over.run_if(not(resource_exists::<crate::net::Online>)),
            )
                .in_set(crate::GameSet::Simulate),
        );
    }
}

/// The world crate's starting kit, the moment a body has a bag: the character's
/// own, or a companion's.
fn pack_the_kit(mut bags: Query<(&mut Bag, Has<Player>), Added<Bag>>) {
    for (mut bag, ours) in &mut bags {
        let kit = match ours {
            true => rareicon_world::items::kit_bag(),
            false => rareicon_world::items::kit_companion(),
        };
        for stack in kit.slots.into_iter().flatten() {
            bag.take_in(stack.into());
        }
    }
}

/// How fresh `stack` is at `now`, sitting at `at`, read off its stamp by
/// the rule the server spoils it by; none for a thing that never wears.
pub fn freshness(i18n: &I18n, stack: &Stack, at: Where, now: WorldTime) -> Option<String> {
    let held = rareicon_world::items::Stack::from(*stack);
    let percent = held.percent(at, now)?;
    let food = held.item.key().is_some_and(rareicon_world::make::is_food);
    use crate::i18n::keys::bag;
    let said = |key| i18n.fmt(key, &[("left", &percent)]);
    Some(match (food, percent) {
        (true, 0) => said(bag::SPOILED),
        (true, _) => said(bag::FRESH),
        (false, 0) => said(bag::WORN_OUT),
        (false, _) => said(bag::WEAR_LEFT),
    })
}

impl From<rareicon_world::items::Stack> for Stack {
    fn from(stack: rareicon_world::items::Stack) -> Stack {
        use rareicon_world::items::Item;
        let (count, worn) = (stack.count, stack.worn);
        let key = match stack.item {
            Item::Garb(garb) => return Stack::Garb(garb.into()),
            Item::Thing(key) => key,
        };
        if let Some(what) = Material::from_key(key) {
            return Stack::Material { what, count, worn };
        }
        if let Some(species) = rareicon_world::yields::FLOWERS
            .iter()
            .position(|known| *known == key)
        {
            return Stack::Flower {
                species,
                count,
                worn,
            };
        }
        if let Some(what) = Drink::from_key(key) {
            return Stack::Drink { what, count };
        }
        let spell = rareicon_world::items::spell_of(key).and_then(|spell| {
            crate::actor::spell::SPELLS
                .into_iter()
                .find(|ours| ours.rules() == spell)
        });
        match spell {
            Some(spell) => Stack::Rune { spell, count },
            None => Stack::Tool { key, count, worn },
        }
    }
}

impl From<Stack> for rareicon_world::items::Stack {
    fn from(stack: Stack) -> Self {
        use rareicon_world::items::Item;
        let count = stack.count();
        let item = match stack {
            Stack::Material { what, .. } => Item::Thing(what.key()),
            Stack::Flower { species, .. } => Item::Thing(rareicon_world::yields::FLOWERS[species]),
            Stack::Garb(garb) => Item::Garb(garb.into()),
            Stack::Rune { spell, .. } => Item::rune(spell.rules()),
            Stack::Drink { what, .. } => Item::Thing(what.key()),
            Stack::Tool { key, .. } => Item::Thing(key),
        };
        rareicon_world::items::Stack {
            worn: stack.worn(),
            ..rareicon_world::items::Stack::new(item, count)
        }
    }
}

/// A message so neither side needs to know who else holds either bag. A full
/// receiving bag is not an error: nothing moves. Online the server rules on it.
#[derive(Event, Message, Debug, Clone, Copy)]
pub struct Give {
    pub from: Entity,
    pub to: Entity,
    /// Which square of `from`'s bag.
    pub square: usize,
    pub count: u16,
}

/// The world crate's pass, between two bodies in its hand reach: the server's
/// rule for a pass between one player's bodies.
fn hand_over(mut given: MessageReader<Give>, mut bags: Query<(&mut Bag, &Transform)>) {
    for give in given.read() {
        let Ok([(mut from, from_at), (mut to, to_at)]) = bags.get_many_mut([give.from, give.to])
        else {
            continue;
        };
        let near = rareicon_world::items::in_hand_reach(
            from_at.translation.truncate(),
            to_at.translation.truncate(),
        );
        if near && !from.0.pass(give.square, give.count, &mut to.0) {
            info!("inventory: that did not fit, so it stays where it was");
        }
    }
}

/// Also `docs/mapdb`'s `harvest_yield` for flower nodes; a test in
/// `crate::docs` holds the two together.
pub use rareicon_world::yields::PICKED;

fn pocket_what_is_picked(mut picked: MessageReader<Harvest>, mut carried: Carried) {
    for harvest in picked.read() {
        // `continue`, not `return`: an unread reader would pile the flowers up
        // and land them all when a body appears.
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        if !bag.take_in(Stack::Flower {
            species: harvest.species,
            count: PICKED,
            worn: Stamp::NEW,
        }) {
            info!(
                "inventory: the bag is full, so the {} is left",
                harvest.name()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_picked_goes_to_whoever_is_being_driven() {
        let mut app = App::new();
        app.add_message::<Harvest>()
            .add_systems(Update, pocket_what_is_picked);
        let mine = app.world_mut().spawn((Player, Bag::default())).id();
        let theirs = app.world_mut().spawn(Bag::default()).id();

        let pick = |app: &mut App| {
            app.world_mut().write_message(Harvest {
                species: 0,
                tile: IVec2::ZERO,
            });
            app.update();
        };
        let held = |app: &App, who: Entity| app.world().entity(who).get::<Bag>().unwrap().used();

        pick(&mut app);
        assert_eq!(held(&app, mine), 1);
        assert_eq!(held(&app, theirs), 0, "it went into somebody else's bag");

        app.world_mut().entity_mut(mine).remove::<Player>();
        app.world_mut().entity_mut(theirs).insert(Player);
        pick(&mut app);
        assert_eq!(held(&app, mine), 1, "it kept filling the body left behind");
        assert_eq!(held(&app, theirs), 1);
    }

    #[test]
    fn what_is_given_changes_hands() {
        use crate::actor::drink::Drink;

        let mut app = App::new();
        app.add_message::<Give>().add_systems(Update, hand_over);
        let from = app
            .world_mut()
            .spawn((Bag::default(), Transform::default()))
            .id();
        let to = app
            .world_mut()
            .spawn((Bag::default(), Transform::from_xyz(30.0, 0.0, 0.0)))
            .id();
        let what = Stack::Drink {
            what: Drink::EctoCooler,
            count: 1,
        };
        app.world_mut()
            .entity_mut(from)
            .get_mut::<Bag>()
            .unwrap()
            .take_in(what);

        app.world_mut().write_message(Give {
            from,
            to,
            square: 0,
            count: 1,
        });
        app.update();

        assert_eq!(app.world().entity(from).get::<Bag>().unwrap().used(), 0);
        assert_eq!(app.world().entity(to).get::<Bag>().unwrap().used(), 1);
    }

    #[test]
    fn nothing_is_handed_across_more_than_hand_reach() {
        let mut app = App::new();
        app.add_message::<Give>().add_systems(Update, hand_over);
        let what = Stack::Flower {
            species: 0,
            count: 2,
            worn: Stamp::NEW,
        };
        let mut bag = Bag::default();
        bag.take_in(what);
        let from = app.world_mut().spawn((bag, Transform::default())).id();
        let far = rareicon_world::items::HAND_REACH + 1.0;
        let to = app
            .world_mut()
            .spawn((Bag::default(), Transform::from_xyz(far, 0.0, 0.0)))
            .id();
        app.world_mut().write_message(Give {
            from,
            to,
            square: 0,
            count: 2,
        });
        app.update();
        assert_eq!(app.world().get::<Bag>(from).unwrap().used(), 1);
        assert_eq!(app.world().get::<Bag>(to).unwrap().used(), 0);
    }

    #[test]
    fn a_thing_that_cannot_be_given_stays_where_it_was() {
        use crate::actor::drink::Drink;

        let mut app = App::new();
        app.add_message::<Give>().add_systems(Update, hand_over);
        let from = app
            .world_mut()
            .spawn((Bag::default(), Transform::default()))
            .id();
        let to = app
            .world_mut()
            .spawn((Bag::default(), Transform::default()))
            .id();
        let what = Stack::Drink {
            what: Drink::EctoCooler,
            count: 1,
        };
        {
            let world = app.world_mut();
            world
                .entity_mut(from)
                .get_mut::<Bag>()
                .unwrap()
                .take_in(what);
            let mut full = world.entity_mut(to);
            let mut bag = full.get_mut::<Bag>().unwrap();
            for slot in bag.slots.iter_mut().take(BAG_SLOTS) {
                *slot = Some(Stack::Material {
                    what: Material::Stone,
                    count: 1,
                    worn: Stamp::NEW,
                });
            }
        }

        app.world_mut().write_message(Give {
            from,
            to,
            square: 0,
            count: 1,
        });
        app.update();

        assert_eq!(
            app.world().entity(from).get::<Bag>().unwrap().used(),
            1,
            "the drink was lost between two bags"
        );
    }

    /// The character gets the whole kit, a companion only its drinks, and both
    /// hold what the server's bags would.
    #[test]
    fn a_body_starts_with_the_world_crates_kit() {
        let mut app = App::new();
        app.add_systems(Update, pack_the_kit);
        let who = app.world_mut().spawn((Player, Bag::default())).id();
        let friend = app.world_mut().spawn(Bag::default()).id();
        app.update();

        let shared = |bag: &Bag| -> Vec<rareicon_world::items::Stack> {
            bag.slots
                .iter()
                .flatten()
                .map(|stack| (*stack).into())
                .collect()
        };
        let kit = |pack: rareicon_world::items::Pack<rareicon_world::items::Stack>| {
            pack.slots.into_iter().flatten().collect::<Vec<_>>()
        };
        assert_eq!(
            shared(app.world().get::<Bag>(who).unwrap()),
            kit(rareicon_world::items::kit_bag())
        );
        assert_eq!(
            shared(app.world().get::<Bag>(friend).unwrap()),
            kit(rareicon_world::items::kit_companion())
        );
    }

    /// The starting clothes are picked from the world crate's counts of the
    /// art, so they have to be the art's.
    #[test]
    fn the_kits_clothes_are_counted_off_the_art() {
        use crate::actor::attire::{Slot, rack};
        use rareicon_world::items::{
            CLOTH_DYES, FORGED_NAMES, LEATHER_DYES, SHIRTS, SHOES, TROUSERS,
        };

        assert_eq!(rack(Slot::Shirt).last(), SHIRTS);
        assert_eq!(rack(Slot::Bottoms).last(), TROUSERS);
        assert_eq!(rack(Slot::Shoes).last(), SHOES);
        assert_eq!(
            rack(Slot::Shirt).dye.table().len(),
            usize::from(CLOTH_DYES + LEATHER_DYES) + FORGED_NAMES.len()
        );
    }

    /// A stack crosses the wire as its key, and comes back the same stack.
    #[test]
    fn every_stack_survives_the_round_trip() {
        let mut stacks: Vec<Stack> = Material::ALL
            .map(|what| Stack::Material {
                what,
                count: 2,
                worn: Stamp {
                    milli: 250,
                    since: 90,
                },
            })
            .into_iter()
            .chain(Drink::ALL.map(|what| Stack::Drink { what, count: 1 }))
            .chain((0..FLOWERS.len()).map(|species| Stack::Flower {
                species,
                count: 3,
                worn: Stamp::NEW,
            }))
            .chain(crate::actor::spell::SPELLS.map(|spell| Stack::Rune { spell, count: 4 }))
            .collect();
        stacks.push(Stack::Garb(Garb {
            slot: crate::actor::attire::Slot::Shirt,
            pick: 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        }));
        for stack in stacks {
            let sent = rareicon_world::items::Stack::from(stack);
            assert_eq!(Stack::from(sent), stack);
            match stack {
                Stack::Material { what, .. } => assert_eq!(sent.item.key(), Some(what.key())),
                Stack::Drink { what, .. } => assert_eq!(sent.item.key(), Some(what.key())),
                _ => {}
            }
        }
    }

    #[test]
    fn flowers_stack_and_garments_do_not() {
        let mut bag = Bag::default();
        let shirt = Garb {
            slot: crate::actor::attire::Slot::Shirt,
            pick: 1,
            hue: 0,
            worn: Stamp::NEW,
            mark: 0,
        };
        for _ in 0..3 {
            assert!(bag.take_in(Stack::Garb(shirt)));
        }
        assert_eq!(bag.used(), 3, "three shirts went into one square");

        for _ in 0..3 {
            assert!(bag.take_in(Stack::Flower {
                species: 0,
                count: 1,
                worn: Stamp::NEW
            }));
        }
        assert_eq!(bag.used(), 4, "the flowers did not stack");
    }

    #[test]
    fn a_full_bag_says_so() {
        let mut bag = Bag::default();
        let bottle = Stack::Drink {
            what: Drink::EctoCooler,
            count: 1,
        };
        for at in 0..BAG_SLOTS {
            assert!(bag.take_in(bottle), "the bag refused square {at}");
        }
        assert_eq!(bag.used(), BAG_SLOTS);
        assert!(!bag.take_in(bottle));
    }

    /// Meat the server stamped reads as fresh here as there, through the
    /// same rule, and keeps its stamp on the way back.
    #[test]
    fn a_stack_reads_as_fresh_here_as_on_the_server() {
        use rareicon_world::items::{Item, item};
        let killed = WorldTime::from_days(2.0);
        let sent = rareicon_world::items::Stack::fresh(Item::Thing(item::MEAT), 4, killed);
        let here = Stack::from(sent);
        assert!(matches!(
            here,
            Stack::Material {
                what: Material::Meat,
                ..
            }
        ));
        assert_eq!(rareicon_world::items::Stack::from(here), sent);
        let en = crate::i18n::english();
        let later = WorldTime::from_days(2.25);
        assert_eq!(sent.percent(Where::Open, later), Some(75));
        assert_eq!(
            freshness(&en, &here, Where::Open, later).as_deref(),
            Some("75% fresh")
        );
        let barrel = Where::inside(item::BARREL);
        assert_eq!(
            freshness(&en, &here, barrel, later).as_deref(),
            Some("88% fresh")
        );
        assert_eq!(
            freshness(&en, &here, Where::Open, WorldTime::from_days(3.0)).as_deref(),
            Some("Spoiled")
        );
        let stone = Stack::Material {
            what: Material::Stone,
            count: 1,
            worn: Stamp::NEW,
        };
        assert_eq!(freshness(&en, &stone, Where::Open, later), None);
    }

    #[test]
    fn freshness_reads_the_chosen_locale() {
        use rareicon_world::items::{Item, item};
        let mut i18n = crate::i18n::english();
        let chosen = kbve_i18n::Catalog::from_json(r#"{"bag": {"spoiled": "Podrido"}}"#);
        i18n.switch("xx", chosen.unwrap());
        let meat = Stack::from(rareicon_world::items::Stack::fresh(
            Item::Thing(item::MEAT),
            1,
            WorldTime::from_days(2.0),
        ));
        let spoiled = WorldTime::from_days(3.0);
        assert_eq!(
            freshness(&i18n, &meat, Where::Open, spoiled).as_deref(),
            Some("Podrido")
        );
        assert_eq!(
            freshness(&i18n, &meat, Where::Open, WorldTime::from_days(2.25)).as_deref(),
            Some("75% fresh")
        );
    }
}
