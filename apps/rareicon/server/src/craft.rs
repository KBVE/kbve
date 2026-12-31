//! Making at a station, ruled: a client names what it wants made, and this
//! end finds the station in reach, the level in the ledger and what the bag
//! holds by `rareicon_world::craft`, holds the body at it for the action's
//! time, and then uses up and pays out. The client gets no say in any of it.

use bevy::prelude::*;
use lightyear::prelude::*;
use mmorpg_net::dim2::{Companion, Craft, Crafted, Driven, Gathered, Position, Wearing};
use mmorpg_net::{GameChannel, PlayerId};
use rareicon_world::craft::{self, Lacking, Recipe};
use rareicon_world::structures::Storey;

use crate::dice::Dice;
use crate::pack::Carrying;
use crate::payout::{Ledger, professions};

pub struct CraftPlugin;

impl Plugin for CraftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Dice>()
            .add_systems(Update, (hear_crafts, finish_crafts).chain());
    }
}

/// A link's body at work on `recipe` until `done`, by this end's clock.
#[derive(Component)]
struct Making {
    recipe: &'static Recipe,
    done: f32,
}

type Hand = (
    &'static ControlledBy,
    Option<&'static PlayerId>,
    Option<&'static Companion>,
    &'static Position,
    Option<&'static Storey>,
    &'static mut Carrying,
    Option<&'static mut Wearing>,
);
type Hands<'w, 's> = Query<'w, 's, Hand, With<Driven>>;

type Held<'a> = (
    u64,
    Vec2,
    Storey,
    Mut<'a, Carrying>,
    Option<Mut<'a, Wearing>>,
);

/// The link's driven body: the player it plays for, where it stands, its bag
/// and what it wears.
fn hand<'a>(hands: &'a mut Hands, link: Entity) -> Option<Held<'a>> {
    hands
        .iter_mut()
        .find(|(owner, ..)| owner.owner == link)
        .and_then(|(_, id, companion, at, storey, bag, wearing)| {
            let player = companion
                .map(|companion| companion.owner.0)
                .or(id.map(|id| id.0))?;
            let storey = storey.copied().unwrap_or(Storey::GROUND);
            Some((player, at.0, storey, bag, wearing))
        })
}

fn level(ledger: &Ledger, player: u64, recipe: &Recipe) -> u32 {
    bevy_skills::level_in(
        professions(),
        &recipe.profession,
        ledger.xp(player, &recipe.profession),
    )
}

fn kit<'a>(wearing: &'a Option<Mut<Wearing>>) -> &'a [rareicon_world::items::Garb] {
    wearing.as_ref().map_or(&[], |wearing| &wearing.0.kit)
}

fn tell(senders: &mut Query<&mut MessageSender<Crafted>>, link: Entity, ruling: Crafted) {
    if let Ok(mut sender) = senders.get_mut(link) {
        sender.send::<GameChannel>(ruling);
    }
}

fn hear_crafts(
    mut commands: Commands,
    time: Res<Time>,
    ledger: Res<Ledger>,
    mut links: Query<(Entity, &mut MessageReceiver<Craft>, Option<&Making>)>,
    mut hands: Hands,
    mut senders: Query<&mut MessageSender<Crafted>>,
) {
    let now = time.elapsed_secs();
    for (link, mut asks, making) in links.iter_mut() {
        for ask in asks.receive() {
            let Some(recipe) = craft::recipe(ask.action) else {
                continue;
            };
            if making.is_some() {
                tell(&mut senders, link, Crafted(Err(Lacking::Busy)));
                continue;
            }
            let Some((player, at, storey, bag, wearing)) = hand(&mut hands, link) else {
                continue;
            };
            let reached = craft::in_reach(recipe, at, storey);
            let level = level(&ledger, player, recipe);
            if let Err(why) = craft::may_wearing(recipe, reached, level, &bag, kit(&wearing)) {
                tell(&mut senders, link, Crafted(Err(why)));
                continue;
            }
            commands.entity(link).insert(Making {
                recipe,
                done: now + recipe.secs_at(level),
            });
        }
    }
}

/// A go whose time is up: made, if the body is still at a station with what
/// it uses, and paid as a gathering is.
#[allow(clippy::too_many_arguments)]
fn finish_crafts(
    mut commands: Commands,
    time: Res<Time>,
    mut ledger: ResMut<Ledger>,
    mut dice: ResMut<Dice>,
    links: Query<(Entity, &Making)>,
    mut hands: Hands,
    mut senders: Query<&mut MessageSender<Crafted>>,
    mut paid: Query<&mut MessageSender<Gathered>>,
    hours: Option<Res<crate::hours::Hours>>,
    mut did: crate::quests::Tell,
) {
    let now = time.elapsed_secs();
    for (link, making) in links.iter() {
        if now < making.done {
            continue;
        }
        commands.entity(link).remove::<Making>();
        let recipe = making.recipe;
        let Some((player, at, storey, mut bag, mut wearing)) = hand(&mut hands, link) else {
            continue;
        };
        let now = crate::combat::now_of(hours.as_deref());
        crate::pack::spoil(&mut bag, now);
        let reached = craft::in_reach(recipe, at, storey);
        let level = level(&ledger, player, recipe);
        let ruled =
            craft::may_wearing(recipe, reached, level, &bag, kit(&wearing)).and_then(|()| {
                match (recipe.binds, wearing.as_mut()) {
                    (Some(_), Some(wearing)) => {
                        craft::bind(recipe, &mut bag, &mut wearing.0, level, now, || dice.unit())
                            .map(|()| Vec::new())
                    }
                    _ => craft::make(recipe, &mut bag, level, || dice.unit()),
                }
            });
        let items = match ruled {
            Ok(items) => items,
            Err(why) => {
                tell(&mut senders, link, Crafted(Err(why)));
                continue;
            }
        };
        for &(key, count) in &items {
            let made = rareicon_world::quests::Deed::Made(key, u32::from(count));
            crate::quests::tell(&mut did, link, made);
        }
        let xp = recipe.xp_at(level);
        let total = ledger.credit(player, &recipe.profession, xp);
        if let Ok(mut sender) = paid.get_mut(link) {
            sender.send::<GameChannel>(Gathered {
                skill: recipe.profession.clone(),
                xp,
                total,
                items,
                at,
            });
        }
        tell(&mut senders, link, Crafted(Ok(recipe.key)));
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use rareicon_world::TILE_SIZE;
    use rareicon_world::items::{Item, Stack, item, placed_as};
    use rareicon_world::structures::{Side, houses};

    use super::*;

    /// Where a body stands on the floor before the first forge in a house.
    fn before_a_forge() -> (Vec2, Storey) {
        let tile = TILE_SIZE as f32;
        houses()
            .find_map(|house| {
                let furnish = house
                    .plan
                    .furnish
                    .iter()
                    .find(|furnish| craft::station_of(furnish.piece) == Some("forge"))?;
                let (_, turn) = placed_as(furnish.piece)?;
                let wall = [Side::North, Side::East, Side::South, Side::West][turn % 4];
                let middle = furnish.tile.as_vec2() + Vec2::splat(0.5) - wall.out().as_vec2();
                Some((house.origin() + middle * tile, Storey(furnish.storey)))
            })
            .expect("a house with a forge")
    }

    fn smelt() -> &'static Recipe {
        craft::recipes()
            .iter()
            .find(|recipe| recipe.action == "smelt-copper-bar")
            .expect("copper is smelted")
    }

    fn at_work(at: Vec2, storey: Storey) -> (World, Entity, Entity) {
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Ledger>();
        world.init_resource::<Dice>();
        let link = world.spawn_empty().id();
        let mut bag = Carrying::default();
        assert!(bag.take_in(Stack::new(Item::Thing(item::COPPER_ORE), 2)));
        let body = world
            .spawn((
                ControlledBy {
                    owner: link,
                    lifetime: default(),
                },
                PlayerId(7),
                Driven,
                Position(at),
                storey,
                bag,
            ))
            .id();
        world.entity_mut(link).insert(Making {
            recipe: smelt(),
            done: 0.0,
        });
        (world, link, body)
    }

    fn holds(world: &World, body: Entity, key: rareicon_world::items::ItemKey) -> u16 {
        world
            .get::<Carrying>(body)
            .unwrap()
            .count(|held| held.item == Item::Thing(key))
    }

    #[test]
    fn a_go_at_the_forge_turns_ore_into_a_bar_and_pays_its_experience() {
        let (at, storey) = before_a_forge();
        let (mut world, link, body) = at_work(at, storey);
        world.init_resource::<Messages<crate::quests::Did>>();
        world.run_system_once(finish_crafts).expect("it ran");
        assert_eq!(holds(&world, body, item::COPPER_ORE), 1);
        assert_eq!(holds(&world, body, item::COPPER_BAR), 1);
        assert!(world.get::<Making>(link).is_none(), "the go is over");
        assert_eq!(
            world.resource::<Ledger>().xp(7, &smelt().profession),
            u64::from(smelt().xp)
        );
        let did: Vec<_> = world
            .resource_mut::<Messages<crate::quests::Did>>()
            .drain()
            .map(|did| (did.link, did.deed))
            .collect();
        assert_eq!(
            did,
            [(
                link,
                rareicon_world::quests::Deed::Made(item::COPPER_BAR, 1)
            )]
        );
    }

    /// Beside the first physick table in a house, on its floor.
    fn beside_a_physick_table() -> (Vec2, Storey) {
        let tile = TILE_SIZE as f32;
        houses()
            .find_map(|house| {
                let furnish =
                    house.plan.furnish.iter().find(|furnish| {
                        craft::station_of(furnish.piece) == Some("physick-table")
                    })?;
                let middle = furnish.tile.as_vec2() + Vec2::new(0.5, 1.5);
                Some((house.origin() + middle * tile, Storey(furnish.storey)))
            })
            .expect("a house with a physick table")
    }

    #[test]
    fn a_first_brew_at_the_physick_table_pays_alchemy_and_leaves_a_potion() {
        let brew = craft::recipes()
            .iter()
            .find(|recipe| recipe.action == "brew-potion")
            .expect("potions are brewed");
        let (at, storey) = beside_a_physick_table();
        let (mut world, link, body) = at_work(at, storey);
        let mut bag = world.get_mut::<Carrying>(body).unwrap();
        for (key, count) in &brew.inputs {
            assert!(bag.take_in(Stack::new(Item::Thing(*key), *count)));
        }
        world.entity_mut(link).insert(Making {
            recipe: brew,
            done: 0.0,
        });
        assert_eq!(level(world.resource::<Ledger>(), 7, brew), 0);
        world.run_system_once(finish_crafts).expect("it ran");
        assert_eq!(holds(&world, body, item::POTION), 1);
        assert_eq!(holds(&world, body, item::HERB), 0);
        assert_eq!(
            world.resource::<Ledger>().xp(7, "alchemy"),
            u64::from(brew.xp)
        );
    }

    /// Beside the first lectern in a house, on its floor.
    fn before_a_lectern() -> (Vec2, Storey) {
        let tile = TILE_SIZE as f32;
        houses()
            .find_map(|house| {
                let furnish = house
                    .plan
                    .furnish
                    .iter()
                    .find(|furnish| craft::station_of(furnish.piece) == Some("lectern"))?;
                let middle = furnish.tile.as_vec2() + Vec2::new(0.5, 1.5);
                Some((house.origin() + middle * tile, Storey(furnish.storey)))
            })
            .expect("a house with a lectern")
    }

    fn at_the_lectern(wearing: Wearing) -> (World, Entity, Entity) {
        let (at, storey) = before_a_lectern();
        let (mut world, link, body) = at_work(at, storey);
        let bind = craft::recipes()
            .iter()
            .find(|recipe| recipe.action == "bind-sigil-of-the-edge")
            .expect("sigils are bound");
        let mut bag = world.get_mut::<Carrying>(body).unwrap();
        assert!(bag.take_in(Stack::new(Item::Thing(item::SIGIL_OF_THE_EDGE), 1)));
        world.entity_mut(body).insert(wearing);
        world
            .resource_mut::<Ledger>()
            .credit(7, "enchanting", 10_000_000);
        world.entity_mut(link).insert(Making {
            recipe: bind,
            done: 0.0,
        });
        (world, link, body)
    }

    #[test]
    fn a_go_at_the_lectern_binds_or_burns_and_the_sword_stays_in_hand() {
        use rareicon_world::items::{Slot, Wardrobe, garb_of};
        let sword = garb_of(item::IRON_SWORD).expect("a sword is held");
        let (mut world, link, body) = at_the_lectern(Wearing(Wardrobe::of(vec![sword])));
        world.run_system_once(finish_crafts).expect("it ran");
        assert_eq!(holds(&world, body, item::SIGIL_OF_THE_EDGE), 0);
        assert!(world.get::<Making>(link).is_none());
        let worn = &world.get::<Wearing>(body).unwrap().0;
        assert!(worn.get(Slot::Sword).is_some(), "the sword was destroyed");
    }

    #[test]
    fn a_binder_with_nothing_on_keeps_the_sigil() {
        let bare = Wearing(rareicon_world::items::Wardrobe::default());
        let (mut world, _, body) = at_the_lectern(bare);
        world.run_system_once(finish_crafts).expect("it ran");
        assert_eq!(holds(&world, body, item::SIGIL_OF_THE_EDGE), 1);
    }

    #[test]
    #[cfg(feature = "sqlite")]
    fn a_saved_garment_from_before_sigils_reads_as_plain() {
        let saved = r#"{"slot":"Hat","pick":2,"hue":1}"#;
        let garb: rareicon_world::items::Garb = serde_json::from_str(saved).expect("it parses");
        assert_eq!(garb.mark, 0);
    }

    /// Past where a recipe is outgrown it still makes what it makes, and
    /// teaches nothing for it.
    #[test]
    fn a_recipe_outgrown_makes_and_teaches_nothing() {
        let (at, storey) = before_a_forge();
        let (mut world, _, body) = at_work(at, storey);
        let outgrown = smelt().practice.outgrown.expect("copper is outgrown");
        let curve = professions().profession(&smelt().profession).unwrap();
        let curve = bevy_skills::XpCurve::of(curve.curve.as_ref().unwrap()).unwrap();
        let had = curve.xp_for_level(outgrown);
        world
            .resource_mut::<Ledger>()
            .credit(7, &smelt().profession, had as u32);
        world.run_system_once(finish_crafts).expect("it ran");
        assert!(holds(&world, body, item::COPPER_BAR) >= 1);
        assert_eq!(world.resource::<Ledger>().xp(7, &smelt().profession), had);
    }

    #[test]
    fn a_body_that_walked_off_makes_nothing() {
        let (at, storey) = before_a_forge();
        let away = at + Vec2::new(8.0 * TILE_SIZE as f32, 0.0);
        let (mut world, link, body) = at_work(away, storey);
        world.run_system_once(finish_crafts).expect("it ran");
        assert_eq!(holds(&world, body, item::COPPER_ORE), 2);
        assert_eq!(holds(&world, body, item::COPPER_BAR), 0);
        assert!(world.get::<Making>(link).is_none());
    }
}
