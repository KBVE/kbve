//! Turns breaking things into bag contents. Sources only announce what happened;
//! this one place decides the yield, so a full bag is handled once and a server
//! can later confirm drops instead of a client granting them.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_items::profession::ProfessionDb;

use crate::GameSet;
use crate::actor::fauna::bird::{Collected, Species};
use crate::actor::fauna::turtle::{Carved, TURTLE_STATS};
use crate::actor::fauna::worm::Turned;
use crate::scenery::chop::Toppled;
use crate::scenery::mine::Broke;
use crate::scenery::tree::Bulk;
use crate::ui::inventory::{Bag, Carried, Stack};

fn materials<const N: usize>(items: [rareicon_world::yields::Item; N]) -> [(Material, u16); N] {
    items.map(|(key, count)| {
        let what = Material::from_key(key).expect("every yield has a bag square");
        (what, count)
    })
}

/// A sapling gives no logs on purpose, so tree age is worth reading before
/// swinging.
pub fn spoils_of(bulk: Bulk) -> [(Material, u16); 3] {
    materials(rareicon_world::yields::wood(bulk))
}

/// mapdb's `harvest_yield` for a boulder, held to it by `crate::docs`. What a
/// stone actually pays is its action's, in ProfessionDB.
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by the tables' tests")
)]
pub const STONE_PER_ROCK: u16 = 1;

/// `docs/mapdb`'s `harvest_yield`, which the test in `crate::docs` holds the
/// tree nodes to; see [`Rooted::node`] for how ages map onto nodes.
///
/// [`Rooted::node`]: crate::scenery::tree::Rooted::node
#[cfg_attr(
    not(test),
    allow(dead_code, reason = "held to its shape by this module's tests")
)]
pub fn worth_of(bulk: Bulk) -> u16 {
    spoils_of(bulk).iter().map(|(_, count)| count).sum()
}

/// Each is a row in `docs/itemdb`, held there by a test in `crate::docs`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    Stone,
    Log,
    Bark,
    Branches,
    Meat,
    Feather,
    Compost,
    Grubs,
    MossyStone,
    CopperOre,
    TinOre,
    IronOre,
    CrystalOre,
    Emerald,
    Sapphire,
    Ruby,
    Diamond,
    Hide,
}

impl Material {
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "held to its shape by tests, not read by the game")
    )]
    pub const ALL: [Material; 18] = [
        Material::Stone,
        Material::Log,
        Material::Bark,
        Material::Branches,
        Material::Meat,
        Material::Feather,
        Material::Compost,
        Material::Grubs,
        Material::MossyStone,
        Material::CopperOre,
        Material::TinOre,
        Material::IronOre,
        Material::CrystalOre,
        Material::Emerald,
        Material::Sapphire,
        Material::Ruby,
        Material::Diamond,
        Material::Hide,
    ];

    pub fn name(self) -> &'static str {
        rareicon_world::items::get(self.key()).name.as_str()
    }

    /// Joins to `docs/itemdb`; these names come from the registry, not the game.
    pub fn key(self) -> rareicon_world::items::ItemKey {
        use kbve_registry::item;
        match self {
            Material::Stone => item::STONE,
            Material::Log => item::LOG,
            Material::Bark => item::BARK,
            Material::Branches => item::BRANCHES,
            Material::Meat => item::MEAT,
            Material::Feather => item::FEATHER,
            Material::Compost => item::COMPOST,
            Material::Grubs => item::GRUBS,
            Material::MossyStone => item::MOSSY_STONE,
            Material::CopperOre => item::COPPER_ORE,
            Material::TinOre => item::TIN_ORE,
            Material::IronOre => item::IRON_ORE,
            Material::CrystalOre => item::CRYSTAL_ORE,
            Material::Emerald => item::EMERALD,
            Material::Sapphire => item::SAPPHIRE,
            Material::Ruby => item::RUBY,
            Material::Diamond => item::DIAMOND,
            Material::Hide => item::HIDE,
        }
    }

    /// The material `key` is, where the bag has one for it.
    pub fn from_key(key: rareicon_world::items::ItemKey) -> Option<Material> {
        Material::ALL
            .into_iter()
            .find(|material| material.key() == key)
    }
}

/// Every profession, from the tables `kbve-registry` baked -- the same ones
/// the server pays by.
///
/// Not a resource: the tables are compiled in and never change, and the rules
/// that read them -- how many blows a stone is -- are plain functions.
pub fn professions() -> &'static ProfessionDb {
    static TABLES: std::sync::LazyLock<ProfessionDb> = std::sync::LazyLock::new(|| {
        ProfessionDb::from_bytes(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes")
    });
    &TABLES
}

/// How many blows of a pick of `bite` break the stone on `tile`, by how long
/// its node's action takes.
pub fn blows_at(tile: IVec2, bite: u32) -> u32 {
    rareicon_world::props::blows_to_break(
        rareicon_world::props::stone_node(tile)
            .and_then(|node| professions().at_node(node))
            .and_then(|action| action.duration_ms),
        bite,
    )
}

/// What a gathering paid.
///
/// Decided by the tables here when playing alone, and by the server online --
/// see `net::pay` -- which is the only difference: either way this is what
/// reaches the bag.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct Paid {
    /// The profession, by its ProfessionDB ref.
    pub skill: String,
    pub xp: u32,
    pub items: Vec<rareicon_world::yields::Item>,
    pub at: Vec2,
    /// The whole of the profession's experience, where the server said so. It
    /// replaces this end's count rather than adding to it.
    pub total: Option<u64>,
}

/// Experience earned, by profession ref.
#[derive(Resource, Default, Debug)]
pub struct Experience(pub HashMap<String, u64>);

impl Experience {
    pub fn level(&self, skill: &str) -> u32 {
        bevy_skills::level_in(
            professions(),
            skill,
            self.0.get(skill).copied().unwrap_or(0),
        )
    }

    /// The level `skill` came to with the `xp` just counted to it, where that
    /// pay crossed into one. Asked of the count after the pay, which a total
    /// from the server replaces rather than adds to, so the level before is
    /// the total less this pay either way.
    pub fn reached(&self, skill: &str, xp: u32) -> Option<u32> {
        let total = self.0.get(skill).copied().unwrap_or(0);
        let was = bevy_skills::level_in(professions(), skill, total.saturating_sub(u64::from(xp)));
        let now = self.level(skill);
        (now > was).then_some(now)
    }
}

/// The level the player lacks for the node `node`, by its action. The server
/// holds a player to the same row.
pub fn lacks_level_for(
    node: &str,
    experience: &Experience,
) -> Option<crate::scenery::harvest::Lacking> {
    let (skill, required) = professions().short_of(node, |skill| experience.level(skill))?;
    let skill = professions()
        .profession(skill)
        .map_or(skill, |profession| profession.name.as_str());
    Some(crate::scenery::harvest::Lacking::Level(skill, required))
}

/// The level the player lacks to pick the flower of `species`.
pub fn lacks_for_flower(
    species: usize,
    experience: &Experience,
) -> Option<crate::scenery::harvest::Lacking> {
    let key = *rareicon_world::yields::FLOWERS.get(species)?;
    let row = rareicon_world::items::get(key);
    let gathered = professions().gather(row.r#ref.as_str())?;
    lacks_level_for(&gathered.resource_node_ref, experience)
}

/// What the player needs and lacks to break the stone on `tile`: the level its
/// action asks first, then the tool.
///
/// The server holds the level to the same rule and cannot see the tool, so the
/// tool is this end's alone to ask about.
pub fn lacks_for_stone(
    tile: IVec2,
    experience: &Experience,
    worn: Option<&crate::actor::attire::Worn>,
) -> Option<crate::scenery::harvest::Lacking> {
    use crate::scenery::harvest::Lacking;

    let node = rareicon_world::props::stone_node(tile)?;
    if let Some(short) = lacks_level_for(node, experience) {
        return Some(short);
    }
    let action = professions().at_node(node)?;
    let held = |tool: &str| match tool {
        "pickaxe" => worn.is_some_and(|worn| {
            worn.get(crate::actor::attire::Slot::Pick)
                .is_some_and(|pick| pick.pick == crate::actor::attire::PICKAXE)
        }),
        // A tool the game has nothing to hold for asks nothing of anybody.
        _ => true,
    };
    action
        .tool_refs
        .iter()
        .find(|tool| !held(tool))
        .map(|_| Lacking::Tool("a pickaxe"))
}

/// Whether the player is levelled for the stone on `tile`, for a companion
/// that works on their behalf.
pub fn levelled_for(experience: &Experience, tile: IVec2) -> bool {
    !matches!(
        lacks_for_stone(tile, experience, None),
        Some(crate::scenery::harvest::Lacking::Level(..))
    )
}

/// What breaking the stone on `tile` pays by the tables.
///
/// Rolled off the tile rather than a generator, like a grave, so breaking the
/// same stone cannot be rerolled.
pub fn stone_pays(professions: &ProfessionDb, tile: IVec2) -> Option<Paid> {
    let action = professions.at_node(rareicon_world::props::stone_node(tile)?)?;
    Some(Paid {
        skill: action.skill_ref.clone(),
        xp: action.xp_reward,
        items: rareicon_world::yields::action(
            &action.action_ref,
            rareicon_world::props::stone_roll(tile),
        ),
        at: (tile.as_vec2() + Vec2::splat(0.5)) * rareicon_world::chunk::TILE_SIZE as f32,
        total: None,
    })
}

pub fn fowl_of(species: Species) -> [(Material, u16); 2] {
    materials(rareicon_world::yields::fowl(species.stats().hp))
}

pub fn shell_of() -> [(Material, u16); 2] {
    materials(rareicon_world::yields::shell(TURTLE_STATS.hp))
}

pub fn grave_of(at: Vec2) -> [(Material, u16); 2] {
    materials(rareicon_world::yields::grave(at))
}

pub struct SpoilsPlugin;

impl Plugin for SpoilsPlugin {
    fn build(&self, app: &mut App) {
        // After the things that raise them, so a drop lands in the bag the
        // same frame.
        app.init_resource::<Experience>().add_message::<Paid>();
        app.add_systems(
            Update,
            (
                // Online the server pays for everything; see `net::pay`.
                (
                    gather_stone,
                    gather_wood,
                    gather_fowl,
                    gather_earth,
                    gather_shell,
                )
                    .run_if(not(resource_exists::<crate::net::Online>)),
                pay.after(gather_stone),
            )
                .in_set(GameSet::Simulate),
        );
    }
}

fn gather_stone(mut broken: MessageReader<Broke>, mut paid: MessageWriter<Paid>) {
    for stone in broken.read() {
        if let Some(pay) = stone_pays(professions(), stone.tile) {
            paid.write(pay);
        }
    }
}

fn pay(
    mut paid: MessageReader<Paid>,
    mut carried: Carried,
    mut experience: ResMut<Experience>,
    online: Option<Res<crate::net::Online>>,
) {
    let online = online.is_some();
    for pay in paid.read() {
        // Wood, meat and flowers are paid with no skill behind them.
        if !pay.skill.is_empty() {
            let had = experience.0.entry(pay.skill.clone()).or_default();
            *had = pay.total.unwrap_or(*had + u64::from(pay.xp));
        }
        // Online the server puts what was paid into the bag it sends.
        if online {
            continue;
        }
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        for &(item, count) in &pay.items {
            if count == 0 {
                continue;
            }
            let flower = rareicon_world::yields::FLOWERS
                .iter()
                .position(|known| *known == item);
            match (Material::from_key(item), flower) {
                (Some(what), _) => give(&mut bag, what, count),
                (None, Some(species)) => {
                    let left = bag.fill(Stack::Flower {
                        species,
                        count,
                        worn: rareicon_world::wear::Stamp::NEW,
                    });
                    if left > 0 {
                        info!("spoils: no room for {item:?} x{left}");
                    }
                }
                // Something the tables pay that the bag has no square for.
                (None, None) => warn!("spoils: nowhere in the bag for {item:?} x{count}"),
            }
        }
    }
}

fn gather_wood(mut felled: MessageReader<Toppled>, mut carried: Carried) {
    for tree in felled.read() {
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        for (what, count) in spoils_of(tree.bulk) {
            // A zero stack would still take a bag square.
            if count > 0 {
                give(&mut bag, what, count);
            }
        }
    }
}

fn gather_fowl(mut taken: MessageReader<Collected>, mut carried: Carried) {
    for bird in taken.read() {
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        for (what, count) in fowl_of(bird.species) {
            if count > 0 {
                give(&mut bag, what, count);
            }
        }
    }
}

fn gather_shell(mut carved: MessageReader<Carved>, mut carried: Carried) {
    for _ in carved.read() {
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        for (what, count) in shell_of() {
            give(&mut bag, what, count);
        }
    }
}

fn gather_earth(mut turned: MessageReader<Turned>, mut carried: Carried) {
    for run in turned.read() {
        let Some(mut bag) = carried.get_mut() else {
            continue;
        };
        for (what, count) in grave_of(run.at) {
            if count > 0 {
                give(&mut bag, what, count);
            }
        }
    }
}

/// A full bag loses what does not fit, as picking a flower does, until
/// overflow has somewhere to go; growing the bag would make it never worth
/// managing.
fn give(bag: &mut Bag, what: Material, count: u16) {
    let left = bag.fill(Stack::Material {
        what,
        count,
        worn: rareicon_world::wear::Stamp::NEW,
    });
    if left > 0 {
        info!("spoils: no room for {} x{left}", what.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::player::Player;
    use rareicon_world::yields::{COMPOST_PER_RUN, MOST_GRUBS};

    #[test]
    fn a_turned_run_always_pays_something_and_sometimes_pays_well() {
        let mut empty = 0;
        let mut most = 0;
        let spots = 400;
        for step in 0..spots {
            let at = Vec2::new(step as f32 * 3.0, (step % 37) as f32 * 5.0);
            let [(compost, earth), (grub, count)] = grave_of(at);
            assert_eq!(compost, Material::Compost);
            assert_eq!(grub, Material::Grubs);
            assert_eq!(earth, COMPOST_PER_RUN);
            assert!(count <= MOST_GRUBS, "{count} grubs out of one hole");
            most = most.max(count);
            if count == 0 {
                empty += 1;
            }
        }
        assert!(empty > 0, "every run had grubs in it");
        assert!(empty < spots / 2, "{empty} of {spots} runs were bare");
        assert!(most > 1, "no run was ever worth more than one grub");
    }

    #[test]
    fn the_same_ground_is_worth_the_same_thing_twice() {
        let at = Vec2::new(71.0, -12.0);
        assert_eq!(grave_of(at), grave_of(at));
    }

    /// Spoils go to whoever is driven, so the world needs a body in it.
    fn quarry() -> App {
        let mut app = App::new();
        app.add_message::<Broke>()
            .add_message::<Toppled>()
            .add_message::<Collected>()
            .add_message::<Paid>()
            .init_resource::<Experience>()
            .add_systems(
                Update,
                ((gather_stone, pay).chain(), gather_wood, gather_fowl),
            );
        app.world_mut().spawn((Player, Bag::default()));
        app
    }

    fn carried(app: &mut App) -> &Bag {
        app.world_mut()
            .query_filtered::<&Bag, With<Player>>()
            .single(app.world())
            .expect("nobody is holding the keys")
    }

    #[test]
    fn a_carved_turtle_is_always_worth_a_meal() {
        let [(what, count), (skin, _)] = shell_of();
        assert_eq!(what, Material::Meat);
        assert_eq!(skin, Material::Hide);
        assert!(count > 0, "a turtle was killed for nothing");
        let bird = fowl_of(Species::Chickadee)
            .into_iter()
            .find(|(what, _)| *what == Material::Meat)
            .map(|(_, count)| count)
            .expect("every bird is asked about meat");
        assert!(count > bird);
    }

    #[test]
    fn a_collected_bird_is_meat_and_feathers() {
        let mut app = quarry();
        app.world_mut().write_message(Collected {
            species: Species::Crow,
            at: Vec2::ZERO,
            born: IVec2::ZERO,
        });
        app.update();

        let bag = carried(&mut app);
        for (what, count) in fowl_of(Species::Crow) {
            assert_eq!(bag.held(what), count, "{}", what.name());
        }
        assert!(bag.held(Material::Meat) > 0, "a crow carved into nothing");
    }

    #[test]
    fn a_bigger_bird_is_worth_more_than_a_smaller_one() {
        let worth = |species| -> u16 { fowl_of(species).iter().map(|(_, n)| n).sum() };
        assert!(worth(Species::Crow) > worth(Species::Chickadee));
        assert!(worth(Species::Chickadee) > worth(Species::Hummingbird));

        let meat = |species| -> u16 {
            fowl_of(species)
                .iter()
                .find(|(what, _)| *what == Material::Meat)
                .expect("every bird is asked about meat")
                .1
        };
        assert_eq!(meat(Species::Hummingbird), 0, "a hummingbird was carved");
        assert!(meat(Species::Crow) > 0);
    }

    #[test]
    fn a_bird_too_small_to_carve_leaves_no_empty_square() {
        let mut app = quarry();
        app.world_mut().write_message(Collected {
            species: Species::Hummingbird,
            at: Vec2::ZERO,
            born: IVec2::ZERO,
        });
        app.update();

        let bag = carried(&mut app);
        assert_eq!(bag.used(), 1, "it filled {} squares", bag.used());
        assert_eq!(bag.held(Material::Meat), 0);
        assert!(bag.held(Material::Feather) > 0, "it gave nothing at all");
    }

    #[test]
    fn every_bird_in_the_garden_is_worth_picking_up() {
        for species in crate::actor::fauna::bird::SPECIES {
            let worth: u16 = fowl_of(species).iter().map(|(_, n)| n).sum();
            assert!(
                worth > 0,
                "{} is not worth bending down for",
                species.name()
            );
        }
    }

    #[test]
    fn breaking_a_stone_pays_what_the_tables_say() {
        let tile = (-200..200)
            .flat_map(|y| (-200..200).map(move |x| IVec2::new(x, y)))
            .find(|tile| rareicon_world::props::stone_node(*tile) == Some("boulder"))
            .expect("no boulder");
        let mut app = quarry();
        app.world_mut().write_message(Broke { tile });
        app.update();

        let bag = carried(&mut app);
        assert_eq!(bag.held(Material::Stone), STONE_PER_ROCK);
        assert_eq!(
            app.world().resource::<Experience>().0.get("mining"),
            Some(&8),
            "gather-stone is worth 8 mining"
        );
    }

    /// Online the server pays, and only the server: the stone this end broke
    /// is not paid for twice.
    #[test]
    fn what_the_server_paid_reaches_the_bag() {
        let mut app = quarry();
        app.world_mut().write_message(Paid {
            skill: "mining".into(),
            xp: 8,
            items: vec![
                (kbve_registry::item::STONE, 1),
                (kbve_registry::item::EMERALD, 1),
            ],
            at: Vec2::ZERO,
            total: Some(8),
        });
        app.update();
        assert_eq!(carried(&mut app).held(Material::Stone), 1);
        assert_eq!(carried(&mut app).held(Material::Emerald), 1);
        assert_eq!(app.world().resource::<Experience>().0["mining"], 8);
    }

    /// The prompt says what stands between the player and a vein, level first.
    #[test]
    fn a_vein_asks_for_its_level_and_then_its_pick() {
        use crate::scenery::harvest::Lacking;

        let find = |kind: &str| {
            (-300..300)
                .flat_map(|y| (-300..300).map(move |x| IVec2::new(x, y)))
                .find(|tile| rareicon_world::props::stone_node(*tile) == Some(kind))
                .unwrap_or_else(|| panic!("no {kind}"))
        };
        let (iron, copper, boulder) = (find("iron-vein"), find("copper-vein"), find("boulder"));
        let green = Experience::default();
        let worn = crate::actor::attire::Worn::nth(0);

        assert_eq!(
            lacks_for_stone(iron, &green, Some(&worn)),
            Some(Lacking::Level("Mining", 15))
        );
        assert_eq!(lacks_for_stone(boulder, &green, None), None);
        assert!(!levelled_for(&green, iron));

        let mut seasoned = Experience::default();
        seasoned.0.insert("mining".into(), 1_000_000);
        assert_eq!(
            lacks_for_stone(copper, &seasoned, None),
            Some(Lacking::Tool("a pickaxe"))
        );
        assert_eq!(lacks_for_stone(copper, &seasoned, Some(&worn)), None);
        assert!(levelled_for(&seasoned, iron));
    }

    /// The server's total is the count, so a client that reconnected is not
    /// left adding to nought.
    #[test]
    fn the_servers_total_replaces_this_ends_count() {
        let mut app = quarry();
        app.world_mut()
            .resource_mut::<Experience>()
            .0
            .insert("mining".into(), 3);
        app.world_mut().write_message(Paid {
            skill: "mining".into(),
            xp: 8,
            items: Vec::new(),
            at: Vec2::ZERO,
            total: Some(400),
        });
        app.update();
        assert_eq!(app.world().resource::<Experience>().0["mining"], 400);
    }

    /// A stone of any kind pays only what the bag has a square for, gems and
    /// all, or the pay is lost on the way in.
    #[test]
    fn everything_a_stone_can_pay_has_a_square_in_the_bag() {
        for (node, _) in rareicon_world::props::STONE_NODES {
            let action = professions()
                .at_node(node)
                .unwrap_or_else(|| panic!("{node} is not mined"));
            for (key, _) in rareicon_world::yields::action(&action.action_ref, || 0.0) {
                assert!(
                    Material::from_key(key).is_some(),
                    "{node} pays {} and the bag has no square for it",
                    rareicon_world::items::get(key).r#ref
                );
            }
        }
    }

    #[test]
    fn felling_a_tree_yields_the_whole_tree() {
        let mut app = quarry();
        app.world_mut().write_message(Toppled {
            cell: IVec2::new(1, 1),
            bulk: Bulk::Young,
        });
        app.update();

        let bag = carried(&mut app);
        for (what, count) in spoils_of(Bulk::Young) {
            assert_eq!(bag.held(what), count, "{}", what.name());
        }
    }

    #[test]
    fn a_veteran_is_worth_felling_and_a_sapling_is_not() {
        let old = spoils_of(Bulk::Old);
        let young = spoils_of(Bulk::Young);
        let sapling = spoils_of(Bulk::Sapling);

        let worth = |pile: [(Material, u16); 3]| -> u16 { pile.iter().map(|(_, n)| n).sum() };
        assert!(worth(old) > worth(young), "an old tree pays no better");
        assert!(worth(young) > worth(sapling));

        let logs = |pile: [(Material, u16); 3]| {
            pile.iter()
                .find(|(what, _)| *what == Material::Log)
                .unwrap()
                .1
        };
        assert_eq!(logs(sapling), 0, "a sapling gave up a log");
        assert!(logs(old) > logs(young));
    }

    #[test]
    fn a_sapling_leaves_no_empty_squares_behind() {
        let mut app = quarry();
        app.world_mut().write_message(Toppled {
            cell: IVec2::ZERO,
            bulk: Bulk::Sapling,
        });
        app.update();

        let bag = carried(&mut app);
        assert_eq!(bag.used(), 1, "a sapling filled {} squares", bag.used());
        assert_eq!(bag.held(Material::Log), 0);
    }

    #[test]
    fn a_second_tree_stacks_rather_than_filling_another_square() {
        let mut app = quarry();
        for _ in 0..3 {
            app.world_mut().write_message(Toppled {
                cell: IVec2::ZERO,
                bulk: Bulk::Young,
            });
        }
        app.update();

        let bag = carried(&mut app);
        assert_eq!(bag.held(Material::Log), 2 * 3);
        // Three trees, three kinds of spoil, three squares.
        assert_eq!(bag.used(), 3, "a woodpile took a square per tree");
    }

    #[test]
    fn a_full_bag_loses_the_drop_rather_than_growing() {
        let mut app = quarry();
        {
            let mut bag = app
                .world_mut()
                .query_filtered::<&mut Bag, With<Player>>()
                .single_mut(app.world_mut())
                .expect("nobody is holding the keys");
            for slot in bag.slots.iter_mut() {
                *slot = Some(Stack::Flower {
                    species: 0,
                    count: 1,
                    worn: rareicon_world::wear::Stamp::NEW,
                });
            }
            // One square that cannot take a stone, so the merge fails too.
            bag.slots[0] = Some(Stack::Flower {
                species: 1,
                count: 1,
                worn: rareicon_world::wear::Stamp::NEW,
            });
        }
        app.world_mut().write_message(Broke { tile: IVec2::ZERO });
        app.update();

        assert_eq!(carried(&mut app).held(Material::Stone), 0);
    }

    #[test]
    fn every_material_is_its_own_row() {
        let mut keys: Vec<_> = Material::ALL.iter().map(|what| what.key()).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), Material::ALL.len(), "two materials share a row");
    }
}
