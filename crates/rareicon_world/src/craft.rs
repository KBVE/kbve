//! Making something at a piece of furniture: the ProfessionDB actions that
//! name a facility, which a station offers, whether a body may take one up,
//! and what it leaves in the bag. Both ends rule by this, the server on a
//! request and the client to say what a station offers and what is lacking.

use bevy_math::Vec2;
use bevy_skills::Practice;
use kbve_proto::kbve::item::v1::PlaceMount;
use kbve_proto::kbve::profession::v1::{ProfessionAction, ProfessionRegistry};
use kbve_registry::professiondb::played_in;
use once_cell::race::OnceBox;
use prost::Message;

use crate::TILE_SIZE;
use crate::clock::WorldTime;
use crate::items::{
    Garb, Item, ItemKey, Pack, Slot, Stack, Wardrobe, binds_to, garb_of, key_of, placed_as,
};
use crate::structures::Storey;
use crate::wear::Where;

/// How far a body may stand from a station's origin and still work at it, in
/// world pixels: a tile and a half, so the far side of a two-tile bench still
/// reaches.
pub const REACH: f32 = TILE_SIZE as f32 * 1.5;

/// The action that reads a garment out of the bag down to what it pays.
const BREAK_DOWN: &str = "break-down-gear";

/// How much surer a binding takes for each level past what it asks.
const SURER_PER_LEVEL: f32 = 0.01;

/// A ProfessionDB action done at a station.
#[derive(Debug)]
pub struct Recipe {
    /// Its row's key, which is what a request names.
    pub key: u32,
    /// Its row's ref, which its outputs are paid by.
    pub action: String,
    /// What a menu calls it.
    pub name: String,
    /// The profession it is of, which its experience is paid to.
    pub profession: String,
    /// The level in that profession it asks.
    pub required_level: u32,
    /// The experience it pays.
    pub xp: u32,
    /// How long one goes takes, in seconds.
    pub secs: f32,
    /// What it uses up.
    pub inputs: Vec<(ItemKey, u16)>,
    /// The item refs of the furniture it may be done at.
    pub stations: Vec<String>,
    /// The sigil it binds and the slot of the garment that takes it, where
    /// it is a binding.
    pub binds: Option<(ItemKey, Slot)>,
    /// What a level comes to at it.
    pub practice: Practice,
}

/// Why a body cannot make something.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lacking {
    /// No station that makes it is in reach.
    Station,
    /// The profession level it asks, which the body has not got.
    Level(u32),
    /// Something it uses up is not in the bag.
    Inputs,
    /// What it makes would not fit in the bag.
    Room,
    /// Still at the last one.
    Busy,
    /// No garment fit for it: nothing plain worn in the slot its sigil binds
    /// to, or nothing in the bag worth breaking down.
    Garment,
    /// The binding failed: the sigil is spent and the garment scorched.
    Fizzled,
}

/// An action's numbers, as its row states them.
pub(crate) fn practice_of(action: &ProfessionAction) -> Practice {
    Practice {
        required: action.required_level,
        outgrown: action.outgrown_level,
        haste: action.haste_per_level.unwrap_or(0.0),
        spare: action.spare_per_level.unwrap_or(0.0),
        care: action.care_per_level.unwrap_or(0.0),
    }
}

/// Whether this game plies the profession `slug`: one tagged with games is
/// plied only in those.
pub fn plied(slug: &str) -> bool {
    static ELSEWHERE: OnceBox<Vec<String>> = OnceBox::new();
    !ELSEWHERE
        .get_or_init(|| {
            let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
                .expect("the baked professiondb decodes");
            Box::new(
                registry
                    .professions
                    .into_iter()
                    .filter(|profession| !played_in(&profession.tags, crate::quests::GAME))
                    .map(|profession| profession.r#ref)
                    .collect(),
            )
        })
        .iter()
        .any(|elsewhere| elsewhere == slug)
}

/// Every action that names a facility, read once.
pub fn recipes() -> &'static [Recipe] {
    static RECIPES: OnceBox<Vec<Recipe>> = OnceBox::new();
    RECIPES.get_or_init(|| {
        let registry = ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes");
        Box::new(
            registry
                .professions
                .into_iter()
                .filter(|profession| plied(&profession.r#ref))
                .flat_map(|profession| {
                    let name = profession.r#ref;
                    profession
                        .actions
                        .into_iter()
                        .map(move |action| (name.clone(), action))
                })
                .filter(|(_, action)| {
                    !action.facility_refs.is_empty() && played_in(&action.tags, crate::quests::GAME)
                })
                .map(|(profession, action)| {
                    let inputs: Vec<(ItemKey, u16)> = action
                        .inputs
                        .iter()
                        .map(|input| {
                            let key = key_of(&input.item_ref).unwrap_or_else(|| {
                                panic!(
                                    "{} uses {}, which docs/itemdb has no row for",
                                    action.r#ref, input.item_ref
                                )
                            });
                            (key, input.quantity.min(u32::from(u16::MAX)) as u16)
                        })
                        .collect();
                    Recipe {
                        key: action.key,
                        practice: practice_of(&action),
                        binds: inputs
                            .iter()
                            .find_map(|(key, _)| Some((*key, binds_to(*key)?))),
                        inputs,
                        name: action.name,
                        profession,
                        required_level: action.required_level,
                        xp: action.xp_reward,
                        secs: action.duration_ms.unwrap_or(1000) as f32 / 1000.0,
                        stations: action.facility_refs,
                        action: action.r#ref,
                    }
                })
                .collect(),
        )
    })
}

/// The recipe a request names.
pub fn recipe(key: u32) -> Option<&'static Recipe> {
    recipes().iter().find(|recipe| recipe.key == key)
}

/// The item a laid piece is, by the ref a recipe names its station by.
pub fn station_of(piece: &str) -> Option<&'static str> {
    placed_as(piece).map(|(row, _)| row.r#ref.as_str())
}

impl Recipe {
    /// How long one go takes a body of `level`.
    pub fn secs_at(&self, level: u32) -> f32 {
        self.practice.secs(self.secs, level)
    }

    /// What one go teaches a body of `level`.
    pub fn xp_at(&self, level: u32) -> u32 {
        self.practice.xp(self.xp, level)
    }

    /// Whether it is made at the laid piece `piece`.
    pub fn made_at(&self, piece: &str) -> bool {
        station_of(piece).is_some_and(|station| self.stations.iter().any(|at| at == station))
    }

    /// Whether it breaks a garment out of the bag down.
    pub fn breaks_down(&self) -> bool {
        self.action == BREAK_DOWN
    }
}

/// Whether the laid piece `piece` is worked square on: drawn facing the
/// camera with no turns, so a body works it from before it facing up the
/// screen, and one pose does whichever end of it the body stands at.
pub fn worked_square_on(piece: &str) -> bool {
    placed_as(piece)
        .and_then(|(row, _)| row.place.as_ref())
        .is_some_and(|place| place.turned.is_empty() && place.mount() == PlaceMount::Ground)
}

/// What the laid piece `piece` offers to make.
pub fn offered_by(piece: &str) -> impl Iterator<Item = &'static Recipe> + '_ {
    recipes().iter().filter(move |recipe| recipe.made_at(piece))
}

/// The nearest station in [`REACH`] of a body at `at` on `storey` that `keep`
/// picks, by its piece and its origin.
fn station_near(at: Vec2, storey: Storey, keep: impl Fn(&str) -> bool) -> Option<(String, Vec2)> {
    crate::furnished::near(at, storey, REACH + TILE_SIZE as f32, keep)
        .into_iter()
        .filter(|(_, origin)| origin.distance(at) <= REACH)
        .min_by(|(_, a), (_, b)| a.distance(at).total_cmp(&b.distance(at)))
}

/// The nearest piece in reach that makes anything, for a body to work at.
pub fn any_station_near(at: Vec2, storey: Storey) -> Option<(String, Vec2)> {
    station_near(at, storey, |piece| offered_by(piece).next().is_some())
}

/// Whether a station that makes `recipe` is in reach of a body at `at`.
pub fn in_reach(recipe: &Recipe, at: Vec2, storey: Storey) -> bool {
    station_near(at, storey, |piece| recipe.made_at(piece)).is_some()
}

/// [`may_wearing`] without the sigil check; callers go through that.
fn may(recipe: &Recipe, reached: bool, level: u32, bag: &Pack<Stack>) -> Result<(), Lacking> {
    if !reached {
        return Err(Lacking::Station);
    }
    if level < recipe.required_level {
        return Err(Lacking::Level(recipe.required_level));
    }
    let short = recipe
        .inputs
        .iter()
        .any(|(key, count)| bag.count(|held| held.item == Item::Thing(*key)) < *count);
    if short {
        return Err(Lacking::Inputs);
    }
    if recipe.breaks_down() && next_broken(bag).is_none() {
        return Err(Lacking::Garment);
    }
    Ok(())
}

/// Whether a body with `level` in the recipe's profession, `bag` and `kit` may
/// take it up: a binding also wants a plain garment on in its sigil's slot.
pub fn may_wearing(
    recipe: &Recipe,
    reached: bool,
    level: u32,
    bag: &Pack<Stack>,
    kit: &[Garb],
) -> Result<(), Lacking> {
    may(recipe, reached, level, bag)?;
    match recipe.binds {
        Some((_, slot)) if !kit.iter().any(|garb| takes_a_sigil(garb, slot)) => {
            Err(Lacking::Garment)
        }
        _ => Ok(()),
    }
}

fn takes_a_sigil(garb: &Garb, slot: Slot) -> bool {
    garb.slot == slot && garb.mark == 0
}

/// The square a break-down takes: the cheapest forged piece in the bag, a
/// bound one only when nothing else is left. What is worn is never touched,
/// so wearing a thing is how a player keeps it, and the wooden tools and
/// clothes a body starts with are not worth reading.
fn next_broken(bag: &Pack<Stack>) -> Option<usize> {
    bag.slots
        .iter()
        .enumerate()
        .filter_map(|(square, held)| match (*held)?.item {
            Item::Garb(garb) if garb.forged() || garb.mark != 0 => {
                let asks = Item::Garb(garb).row().map_or(0, crate::items::price);
                Some(((garb.mark != 0, asks, square), square))
            }
            _ => None,
        })
        .min()
        .map(|(_, square)| square)
}

/// The garment a break-down would take out of `bag`, for a list to warn of.
pub fn broken_next(bag: &Pack<Stack>) -> Option<Garb> {
    match bag.slots[next_broken(bag)?]?.item {
        Item::Garb(garb) => Some(garb),
        Item::Thing(_) => None,
    }
}

/// The square what the itemdb row at `key` takes: a garment is worn, and so
/// held as one.
fn stack_of(key: ItemKey, count: u16) -> Stack {
    Stack::new(garb_of(key).map_or(Item::Thing(key), Item::Garb), count)
}

/// One go at `recipe` out of `bag` by a body of `level`: its inputs used up
/// and its outputs put in, or the bag left as it was and why. `roll` is asked
/// as [`crate::yields::action`] asks it, and once more for a spare.
pub fn make(
    recipe: &Recipe,
    bag: &mut Pack<Stack>,
    level: u32,
    mut roll: impl FnMut() -> f32,
) -> Result<Vec<crate::yields::Item>, Lacking> {
    let mut after = spent(recipe, bag)?;
    if recipe.breaks_down() {
        let square = next_broken(&after).ok_or(Lacking::Garment)?;
        after.slots[square] = None;
    }
    let made = crate::yields::action(&recipe.action, &mut roll);
    let made = crate::yields::spare(made, recipe.practice.spare_chance(level), roll);
    for (key, count) in &made {
        if after.fill(stack_of(*key, *count)) > 0 {
            return Err(Lacking::Room);
        }
    }
    *bag = after;
    Ok(made)
}

/// `bag` with `recipe`'s inputs used up.
fn spent(recipe: &Recipe, bag: &Pack<Stack>) -> Result<Pack<Stack>, Lacking> {
    let mut after = bag.clone();
    for (key, count) in &recipe.inputs {
        for _ in 0..*count {
            if !after.spend_one(|held| held.item == Item::Thing(*key)) {
                return Err(Lacking::Inputs);
            }
        }
    }
    Ok(after)
}

/// One go at the binding `recipe` onto `kit` by a body of `level`. Its row's
/// output chance rules whether the sigil takes; [`Lacking::Fizzled`] is the
/// one refusal that leaves the bag changed, for the sigil burns either way
/// and the garment is scorched, never lost.
pub fn bind(
    recipe: &Recipe,
    bag: &mut Pack<Stack>,
    kit: &mut Wardrobe,
    level: u32,
    now: WorldTime,
    mut roll: impl FnMut() -> f32,
) -> Result<(), Lacking> {
    let Some((sigil, slot)) = recipe.binds else {
        return Err(Lacking::Garment);
    };
    let garb = kit
        .kit
        .iter_mut()
        .find(|garb| takes_a_sigil(garb, slot))
        .ok_or(Lacking::Garment)?;
    *bag = spent(recipe, bag)?;
    let surer = level.saturating_sub(recipe.required_level) as f32 * SURER_PER_LEVEL;
    if crate::yields::action(&recipe.action, || roll() - surer).is_empty() {
        garb.scorched(Where::Worn, now);
        return Err(Lacking::Fizzled);
    }
    garb.mark = sigil.0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fauna::{Creature, grown};
    use crate::items::item;
    use crate::sheet::{BIRDS, NpcId, SLIMES};

    fn named(action: &str) -> &'static Recipe {
        recipes()
            .iter()
            .find(|recipe| recipe.action == action)
            .unwrap_or_else(|| panic!("no recipe {action}"))
    }

    fn holding(stacks: &[(ItemKey, u16)]) -> Pack<Stack> {
        let mut bag = Pack::default();
        for (key, count) in stacks {
            assert!(bag.take_in(stack_of(*key, *count)));
        }
        bag
    }

    #[test]
    fn a_station_offers_what_names_it() {
        let at = |piece: &str| -> Vec<&str> {
            offered_by(piece)
                .map(|recipe| recipe.action.as_str())
                .collect()
        };
        assert!(at("forge_e").contains(&"smelt-copper-bar"));
        assert!(at("workbench_y").contains(&"scrape-pelt"));
        assert!(at("workbench_y").contains(&"stitch-leather-boots"));
        assert!(!at("workbench_y").contains(&"tan-leather"));
        assert!(at("barrel").is_empty());
    }

    #[test]
    fn a_pelt_is_scraped_to_a_hide_and_the_bag_says_so() {
        let scrape = named("scrape-pelt");
        let mut bag = holding(&[(item::WOLF_PELT, 2)]);
        assert_eq!(may(scrape, true, 0, &bag), Ok(()));
        let made = make(scrape, &mut bag, 0, || 0.0).expect("scraped");
        assert_eq!(made, vec![(item::HIDE, 1)]);
        assert_eq!(
            bag.count(|held| held.item == Item::Thing(item::WOLF_PELT)),
            1
        );
        assert_eq!(bag.count(|held| held.item == Item::Thing(item::HIDE)), 1);
    }

    #[test]
    fn nothing_is_made_away_from_a_station_or_short_of_what_it_uses() {
        let smelt = named("smelt-iron-bar");
        let bag = holding(&[(item::IRON_ORE, 1)]);
        assert_eq!(may(smelt, false, 99, &bag), Err(Lacking::Station));
        assert_eq!(
            may(smelt, true, 0, &bag),
            Err(Lacking::Level(smelt.required_level))
        );
        assert_eq!(may(smelt, true, 99, &bag), Err(Lacking::Inputs));
        let mut short = bag.clone();
        assert_eq!(make(smelt, &mut short, 0, || 0.0), Err(Lacking::Inputs));
        assert_eq!(short, bag, "a refused go leaves the bag as it was");
    }

    #[test]
    fn a_fire_flask_takes_the_collier_the_woodsman_and_the_meadow() {
        let brew = named("pitch-fire-flask");
        let mut bag = holding(&[(item::COAL, 1), (item::BRANCHES, 2), (item::BUTTERCUP, 1)]);
        assert_eq!(
            make(brew, &mut bag, 0, || 0.0),
            Ok(vec![(item::FIRE_FLASK, 1)])
        );
        assert_eq!(bag.used(), 1);
    }

    #[test]
    fn mossy_stone_gives_up_a_herb_and_stays_a_stone() {
        let mut bag = holding(&[(item::MOSSY_STONE, 1)]);
        let made = make(named("scrape-moss"), &mut bag, 0, || 0.0).expect("scraped");
        assert_eq!(made, vec![(item::STONE, 1), (item::HERB, 1)]);
    }

    #[test]
    fn the_collier_still_burns_logs() {
        let uses = crate::villagers::recipe(crate::sheet::NpcId::of("collier"))
            .expect("a collier")
            .uses;
        assert_eq!(uses, &[item::LOG]);
    }

    #[test]
    fn stitched_boots_go_in_the_bag_as_a_garment() {
        let stitch = named("stitch-leather-boots");
        let mut bag = holding(&[(item::LEATHER, 2)]);
        make(stitch, &mut bag, 0, || 0.0).expect("stitched");
        assert!(
            bag.slots
                .iter()
                .flatten()
                .any(|held| matches!(held.item, Item::Garb(_)))
        );
    }

    #[test]
    fn a_smithy_forge_is_worked_at_from_the_floor_before_it() {
        let tile = TILE_SIZE as f32;
        let (at, storey, piece) = crate::structures::houses()
            .find_map(|house| {
                let furnish = house
                    .plan
                    .furnish
                    .iter()
                    .find(|furnish| station_of(furnish.piece) == Some("forge"))?;
                let (_, turn) = placed_as(furnish.piece)?;
                use crate::structures::Side;
                let wall = [Side::North, Side::East, Side::South, Side::West][turn % 4];
                let middle = furnish.tile.as_vec2() + Vec2::splat(0.5);
                let before = -wall.out().as_vec2();
                Some((
                    house.origin() + (middle + before) * tile,
                    Storey(furnish.storey),
                    furnish.piece,
                ))
            })
            .expect("a house with a forge");
        let smelt = named("smelt-copper-bar");
        assert!(
            in_reach(smelt, at, storey),
            "{piece} out of reach from before it"
        );
        let (found, _) = any_station_near(at, storey).expect("a station");
        assert_eq!(station_of(&found), Some("forge"));
        assert!(!in_reach(smelt, at + Vec2::new(6.0 * tile, 0.0), storey));
    }

    /// Where a body stands to work the first `station` in a house.
    fn before(station: &str) -> (Vec2, Storey) {
        use crate::structures::Side;
        let tile = TILE_SIZE as f32;
        crate::structures::houses()
            .find_map(|house| {
                let furnish = house
                    .plan
                    .furnish
                    .iter()
                    .find(|furnish| station_of(furnish.piece) == Some(station))?;
                let (_, turn) = placed_as(furnish.piece)?;
                let wall = [Side::North, Side::East, Side::South, Side::West][turn % 4];
                let middle = furnish.tile.as_vec2() + Vec2::splat(0.5) - wall.out().as_vec2();
                Some((house.origin() + middle * tile, Storey(furnish.storey)))
            })
            .unwrap_or_else(|| panic!("no house with a {station}"))
    }

    /// Any house's fire cooks: what is raw off the land is made better at
    /// the nearest hearth, from nothing in the way of levels.
    #[test]
    fn a_hearth_cooks_from_level_nought() {
        let (at, storey) = before("hearth");
        let roast = named("roast-meat");
        assert!(in_reach(roast, at, storey), "a hearth out of reach");
        let mut bag = holding(&[(item::MEAT, 1)]);
        assert_eq!(may(roast, true, 0, &bag), Ok(()));
        assert_eq!(
            make(roast, &mut bag, 0, || 0.0),
            Ok(vec![(item::ROAST_MEAT, 1)])
        );
        assert_eq!(bag.count(|held| held.item == Item::Thing(item::MEAT)), 0);
    }

    /// Every trade a player can start cold: something at level nought with
    /// nothing asked of the bag it could not have come by.
    #[test]
    fn cooking_and_leather_each_start_at_level_nought() {
        for action in ["mill-flour", "roast-meat", "fry-egg", "tan-leather"] {
            assert_eq!(named(action).required_level, 0, "{action}");
            assert!(named(action).xp > 0, "{action} teaches nothing");
        }
    }

    #[test]
    fn smoked_salmon_is_worth_the_bark_it_burns() {
        let smoke = named("smoke-salmon");
        assert!(smoke.inputs.contains(&(item::BARK, 1)));
        let keeps = |key| crate::items::get(key).wear.as_ref().map(|wear| wear.life);
        assert!(keeps(item::SMOKED_SALMON) > keeps(item::GRILLED_SALMON));
    }

    #[test]
    fn the_tanning_rack_is_worked_square_on_and_a_forge_is_not() {
        assert!(worked_square_on("tanning_rack"));
        assert!(!worked_square_on("forge_e"));
        assert!(offered_by("tanning_rack").any(|recipe| recipe.action == "tan-leather"));
    }

    /// An ore or a gem off the seam goes into something forged, or the
    /// climb to it is for nothing.
    #[test]
    fn everything_a_vein_gives_goes_into_something_forged() {
        let veins = [
            "gather-copper-ore",
            "gather-tin-ore",
            "gather-iron-ore",
            "gather-crystal-ore",
        ];
        for (key, _) in veins
            .iter()
            .flat_map(|vein| crate::yields::action(vein, || 0.0))
        {
            assert!(
                recipes()
                    .iter()
                    .any(|recipe| recipe.profession == "smithing"
                        && recipe.inputs.iter().any(|(input, _)| *input == key)),
                "nothing uses {}",
                crate::items::get(key).r#ref
            );
        }
    }

    /// Worn or held, each forged piece does something: a row that made a
    /// garment nobody felt was how the iron sword shipped.
    #[test]
    fn everything_forged_does_something_in_the_hand_or_on_the_back() {
        let forged = recipes()
            .iter()
            .filter(|recipe| recipe.action.starts_with("forge-"))
            .filter_map(|recipe| crate::yields::sure(&recipe.action))
            .filter_map(|(key, _)| garb_of(key).map(|garb| (key, garb)));
        for (key, garb) in forged {
            let armor = crate::items::armor_worn(&[garb], crate::clock::WorldTime::default());
            let plain = matches!(
                crate::items::get(key).r#ref.as_str(),
                "pickaxe" | "felling-axe" | "hoe" | "fishing-rod"
            );
            assert!(
                plain || garb.attack() > 0 || armor > 0,
                "{} does nothing",
                crate::items::get(key).r#ref
            );
        }
    }

    /// Each rung of a ladder asks more of a smith than the one below and
    /// gives more for it, and none asks less than what it is forged from.
    #[test]
    fn each_tier_asks_more_and_is_worth_more() {
        let ladder = [
            "forge-pickaxe",
            "forge-bronze-pickaxe",
            "forge-iron-pickaxe",
            "forge-crystal-pickaxe",
            "forge-diamond-pickaxe",
        ];
        let rungs: Vec<(u32, u32, f32)> = ladder
            .iter()
            .map(|action| {
                let recipe = named(action);
                let (key, _) = crate::yields::sure(action).expect("it makes a pick");
                let garb = garb_of(key).expect("a pick is held");
                (recipe.required_level, garb.bite(), garb.wear().life)
            })
            .collect();
        assert_eq!(rungs[0].1, 0, "the common pick is the one to beat");
        for pair in rungs.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{rungs:?}");
            assert!(pair[0].1 < pair[1].1, "{rungs:?}");
            assert!(pair[0].2 < pair[1].2, "{rungs:?}");
        }
        for recipe in recipes()
            .iter()
            .filter(|recipe| recipe.profession == "smithing")
        {
            for bar in [
                ("bronze-bar", "smelt-bronze-bar"),
                ("iron-bar", "smelt-iron-bar"),
                ("crystal-bar", "smelt-crystal-bar"),
            ] {
                let uses = recipe
                    .inputs
                    .iter()
                    .any(|(input, _)| Some(*input) == key_of(bar.0));
                assert!(
                    !uses || recipe.required_level >= named(bar.1).required_level,
                    "{} comes before its own metal",
                    recipe.action
                );
            }
        }
    }

    /// What the world gives up without a recipe: picked, dug, mined or off a
    /// stall. A brew asking for anything else is a dead end.
    fn found_in_the_world(key: ItemKey) -> bool {
        crate::yields::FLOWERS.contains(&key)
            || crate::items::MATERIALS.contains(&key)
            || [item::HERB, item::MUSHROOM].contains(&key)
    }

    /// Recipes whose inputs nothing gives yet, each with what it waits on.
    /// A new entry here is a dead row at a station a player can stand at.
    const WAITING_ON: [(&str, &str); 0] = [];

    /// Whether the world grows creatures of `npc`'s row: `docs/npcdb` is other
    /// games' too.
    fn spawned(npc: NpcId) -> bool {
        [
            Creature::Bird,
            Creature::Slime,
            Creature::Turtle,
            Creature::Worm,
            Creature::Dragon,
            Creature::Wolf,
        ]
        .into_iter()
        .any(|kind| (0..BIRDS.len() as u32).any(|roll| grown(kind, roll) == npc))
    }

    /// Whatever a player can come by: found, gathered, grown, bought, looted
    /// off a creature the world grows or made at some station, the last by any
    /// recipe and not only one they can reach yet.
    fn come_by(key: ItemKey) -> bool {
        use kbve_proto::kbve::npc::v1::NpcRegistry;
        let refs_of = |want: &str| key_of(want) == Some(key);
        found_in_the_world(key)
            || crate::villagers::sold_at_a_stall(key)
            || crate::crop::crops().iter().any(|crop| crop.yields == key)
            || ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
                .expect("the baked professiondb decodes")
                .professions
                .iter()
                .filter(|profession| plied(&profession.r#ref))
                .flat_map(|profession| &profession.actions)
                .filter(|action| played_in(&action.tags, crate::quests::GAME))
                .flat_map(|action| &action.outputs)
                .any(|output| refs_of(&output.item_ref))
            || NpcRegistry::decode(kbve_registry::NPCDB)
                .expect("the baked creature registry decodes")
                .npcs
                .iter()
                .filter(|npc| spawned(NpcId::of(&npc.r#ref)))
                .filter_map(|npc| npc.loot.as_ref())
                .flat_map(|loot| &loot.entries)
                .any(|entry| refs_of(&entry.item_ref))
    }

    #[test]
    fn only_a_creature_the_world_grows_is_looted() {
        for slug in
            BIRDS
                .iter()
                .chain(&SLIMES)
                .chain(&["box-turtle", "garden-worm", "dragon", "wolf"])
        {
            assert!(spawned(NpcId::of(slug)), "{slug}");
        }
        for slug in ["mechamutt", "glass-slime", "timber-wolf"] {
            assert!(!spawned(NpcId::of(slug)), "{slug}");
        }
        let scrap = item::SCRAP_METAL;
        assert!(
            crate::yields::loot(NpcId::of("mechamutt"), || 0.0)
                .iter()
                .any(|(key, _)| *key == scrap)
        );
        assert!(!come_by(scrap), "scrap off a creature nobody meets");
    }

    #[test]
    fn every_recipe_at_a_station_uses_what_a_player_can_come_by() {
        let mut dead: Vec<String> = Vec::new();
        for recipe in recipes() {
            let waits = WAITING_ON
                .iter()
                .any(|(action, _)| *action == recipe.action);
            let lacking: Vec<&str> = recipe
                .inputs
                .iter()
                .filter(|(key, _)| !come_by(*key))
                .map(|(key, _)| crate::items::get(*key).r#ref.as_str())
                .collect();
            match (lacking.is_empty(), waits) {
                (true, true) => dead.push(format!("{} has its inputs now", recipe.action)),
                (false, false) => dead.push(format!("{} uses {lacking:?}", recipe.action)),
                _ => {}
            }
        }
        assert!(dead.is_empty(), "{dead:#?}");
    }

    /// What each recipe at a station leaves, by its row.
    fn outputs_of(action: &str) -> Vec<ItemKey> {
        ProfessionRegistry::decode(kbve_registry::PROFESSIONDB)
            .expect("the baked professiondb decodes")
            .professions
            .iter()
            .flat_map(|profession| &profession.actions)
            .filter(|row| row.r#ref == action)
            .flat_map(|row| &row.outputs)
            .filter_map(|output| key_of(&output.item_ref))
            .collect()
    }

    /// The trade's recipes in the order a player could first make each,
    /// starting with only `from` and what was made before.
    fn walked(profession: &str, from: &[ItemKey]) -> Vec<&'static str> {
        let mut have: Vec<ItemKey> = from.to_vec();
        let mut made: Vec<&'static str> = Vec::new();
        loop {
            let next = recipes().iter().find(|recipe| {
                recipe.profession == profession
                    && !made.contains(&recipe.action.as_str())
                    && recipe.inputs.iter().all(|(key, _)| have.contains(key))
            });
            let Some(recipe) = next else { return made };
            have.extend(outputs_of(&recipe.action));
            made.push(recipe.action.as_str());
        }
    }

    #[test]
    fn leatherworking_walks_from_a_bought_pelt_to_the_last_stitch() {
        let pelt = key_of("wolf-pelt").expect("a wolf-pelt row");
        assert!(
            crate::villagers::sold_at_a_stall(pelt),
            "no stall sells a pelt"
        );
        let made = walked("leatherworking", &[pelt]);
        let trade: Vec<&str> = recipes()
            .iter()
            .filter(|recipe| recipe.profession == "leatherworking")
            .map(|recipe| recipe.action.as_str())
            .collect();
        assert!(trade.len() >= 5, "leatherworking lost its rows: {trade:?}");
        for action in &trade {
            assert!(made.contains(action), "{action} is out of reach: {made:?}");
        }
        let at = |action| made.iter().position(|made| *made == action).unwrap();
        assert!(at("scrape-pelt") < at("tan-leather"));
        assert!(at("tan-leather") < at("stitch-leather-boots"));
    }

    #[test]
    fn carpentry_offers_workbench_recipes_but_not_the_chuckrpg_bow() {
        assert!(plied("carpentry"));
        for action in [
            "build-barrel",
            "build-buckler",
            "build-chest",
            "build-crate",
            "build-stool",
            "build-table",
            "build-wooden-shield",
            "carve-staff-shaft",
            "saw-planks",
            "shave-arrows",
        ] {
            let recipe = named(action);
            assert_eq!(recipe.profession, "carpentry", "{action}");
            assert!(recipe.made_at("workbench_y"), "{action}");
        }
        assert!(
            recipes()
                .iter()
                .all(|recipe| recipe.action != "tiller-recurve-bow")
        );
    }

    #[test]
    fn another_games_trades_are_not_plied_here() {
        for slug in ["engineering", "shadowcraft", "necromancy"] {
            assert!(!plied(slug), "{slug}");
            assert!(
                recipes().iter().all(|recipe| recipe.profession != slug),
                "{slug} at a station"
            );
        }
        for slug in ["leatherworking", "mining", "thievery", "enchanting"] {
            assert!(plied(slug), "{slug}");
        }
    }

    #[test]
    fn every_brew_is_made_of_what_a_player_can_lay_hands_on() {
        let brews: Vec<&Recipe> = recipes()
            .iter()
            .filter(|recipe| recipe.profession == "alchemy")
            .collect();
        assert!(brews.len() >= 9, "alchemy lost its bands");
        for brew in brews {
            assert_eq!(brew.stations, ["physick-table"], "{}", brew.action);
            for (key, _) in &brew.inputs {
                assert!(
                    found_in_the_world(*key),
                    "{} uses {}, which nothing gives",
                    brew.action,
                    crate::items::get(*key).r#ref
                );
            }
            let (made, _) = crate::yields::sure(&brew.action).expect("it makes something");
            assert!(
                crate::items::DRINKS.contains(&made),
                "{} makes what nobody can drink",
                brew.action
            );
        }
    }

    #[test]
    fn a_tier_is_a_row_of_its_own_in_the_hand() {
        let picks = [
            item::PICKAXE,
            item::BRONZE_PICKAXE,
            item::IRON_PICKAXE,
            item::CRYSTAL_PICKAXE,
            item::DIAMOND_PICKAXE,
        ];
        for key in picks {
            let held = garb_of(key).expect("a pick is held");
            assert_eq!(Item::Garb(held).row(), Some(key));
        }
    }

    fn sword_in_hand() -> Wardrobe {
        Wardrobe::of(vec![garb_of(item::IRON_SWORD).expect("a sword is held")])
    }

    #[test]
    fn a_lectern_scribes_and_binds() {
        let at = |piece: &str| -> Vec<&str> {
            offered_by(piece)
                .map(|recipe| recipe.action.as_str())
                .collect()
        };
        for action in ["scribe-heal-rune", "bind-sigil-of-the-edge", BREAK_DOWN] {
            assert!(at("lectern").contains(&action), "{action}");
        }
    }

    #[test]
    fn a_wizard_tower_keeps_a_lectern_on_its_ground_floor() {
        let tower = crate::structures::houses()
            .filter(|house| {
                house
                    .plan
                    .furnish
                    .iter()
                    .any(|at| at.piece == "stall_arcana_s")
            })
            .collect::<Vec<_>>();
        assert!(!tower.is_empty(), "no tower to look in");
        for house in tower {
            assert!(house.plan.furnish.iter().any(|furnish| {
                station_of(furnish.piece) == Some("lectern") && furnish.storey == 0
            }));
        }
    }

    #[test]
    fn every_spell_a_body_starts_with_can_be_scribed() {
        for spell in crate::spells::SPELLS {
            let rune = crate::items::rune(spell);
            assert!(
                recipes()
                    .iter()
                    .any(|recipe| recipe.profession == "enchanting"
                        && crate::yields::sure(&recipe.action) == Some((rune, 1))),
                "nothing scribes {}",
                crate::items::get(rune).r#ref
            );
        }
    }

    #[test]
    fn a_rune_is_scribed_from_what_lies_about_at_level_nought() {
        let scribe = named("scribe-heal-rune");
        let mut bag = holding(&[(item::STONE, 1), (item::DAISY, 2)]);
        assert_eq!(may(scribe, true, 0, &bag), Ok(()));
        assert_eq!(
            make(scribe, &mut bag, 0, || 0.0),
            Ok(vec![(item::HEAL_RUNE, 1)])
        );
    }

    #[test]
    fn a_sigil_that_takes_marks_the_garment_it_binds_to() {
        let edge = named("bind-sigil-of-the-edge");
        let mut bag = holding(&[(item::SIGIL_OF_THE_EDGE, 1)]);
        let mut kit = sword_in_hand();
        let bare = kit.get(Slot::Sword).expect("held").attack();
        assert_eq!(may_wearing(edge, true, 20, &bag, &kit.kit), Ok(()));
        let now = WorldTime::default();
        assert_eq!(bind(edge, &mut bag, &mut kit, 20, now, || 0.0), Ok(()));
        let sword = kit.get(Slot::Sword).expect("held");
        assert_eq!(sword.sigil(), Some(item::SIGIL_OF_THE_EDGE));
        assert!(sword.attack() > bare);
        assert_eq!(bag.count(|_| true), 0, "the sigil stayed in the bag");
    }

    #[test]
    fn a_sigil_that_fails_burns_and_scorches_but_never_destroys() {
        let edge = named("bind-sigil-of-the-edge");
        let mut bag = holding(&[(item::SIGIL_OF_THE_EDGE, 1)]);
        let mut kit = sword_in_hand();
        let now = WorldTime::default();
        let was = kit.get(Slot::Sword).expect("held").left(Where::Worn, now);
        assert_eq!(
            bind(edge, &mut bag, &mut kit, 20, now, || 0.99),
            Err(Lacking::Fizzled)
        );
        let sword = kit.get(Slot::Sword).expect("the sword survives");
        assert_eq!(sword.mark, 0);
        assert!(sword.left(Where::Worn, now) < was, "no wear taken");
        assert_eq!(bag.count(|_| true), 0, "the sigil was not spent");
    }

    #[test]
    fn a_garment_takes_one_sigil_and_only_where_it_is_worn() {
        let edge = named("bind-sigil-of-the-edge");
        let bag = holding(&[(item::SIGIL_OF_THE_EDGE, 2)]);
        assert_eq!(
            may_wearing(edge, true, 20, &bag, &[]),
            Err(Lacking::Garment),
            "bound to a sword nobody holds"
        );
        let mut kit = sword_in_hand();
        let mut spare = bag.clone();
        let now = WorldTime::default();
        assert_eq!(bind(edge, &mut spare, &mut kit, 20, now, || 0.0), Ok(()));
        assert_eq!(
            may_wearing(edge, true, 20, &spare, &kit.kit),
            Err(Lacking::Garment),
            "a second sigil went on"
        );
    }

    #[test]
    fn the_more_practised_a_binder_the_surer_it_takes() {
        let edge = named("bind-sigil-of-the-edge");
        let now = WorldTime::default();
        let mut bag = holding(&[(item::SIGIL_OF_THE_EDGE, 2)]);
        let mut green = sword_in_hand();
        assert_eq!(
            bind(edge, &mut bag, &mut green, 20, now, || 0.75),
            Err(Lacking::Fizzled)
        );
        let mut old_hand = sword_in_hand();
        assert_eq!(
            bind(edge, &mut bag, &mut old_hand, 40, now, || 0.75),
            Ok(())
        );
    }

    #[test]
    fn breaking_down_takes_the_cheapest_forged_piece_and_pays_ash() {
        let down = named(BREAK_DOWN);
        let mut bag = holding(&[
            (item::COAL, 1),
            (item::CRYSTAL_SWORD, 1),
            (item::BRONZE_SWORD, 1),
            (item::PICKAXE, 1),
        ]);
        assert_eq!(broken_next(&bag), garb_of(item::BRONZE_SWORD));
        assert_eq!(may(down, true, 0, &bag), Ok(()));
        let made = make(down, &mut bag, 0, || 0.99).expect("broken down");
        assert_eq!(made, vec![(item::RUNE_ASH, 1)]);
        let left = |key| bag.count(|held| held.item.is(key));
        assert_eq!(left(item::BRONZE_SWORD), 0);
        assert_eq!(left(item::CRYSTAL_SWORD), 1);
        assert_eq!(left(item::PICKAXE), 1, "a plain tool was read to ash");
    }

    #[test]
    fn a_bound_piece_goes_last_and_plain_kit_never() {
        let down = named(BREAK_DOWN);
        let plain = holding(&[(item::COAL, 1), (item::PICKAXE, 1)]);
        assert_eq!(may(down, true, 0, &plain), Err(Lacking::Garment));
        let mut bag = holding(&[(item::CRYSTAL_SWORD, 1)]);
        let cheap = Garb {
            mark: item::SIGIL_OF_THE_EDGE.0,
            ..garb_of(item::BRONZE_SWORD).expect("a sword is held")
        };
        assert!(bag.take_in(Stack::new(Item::Garb(cheap), 1)));
        assert_eq!(broken_next(&bag), garb_of(item::CRYSTAL_SWORD));
    }

    #[test]
    fn a_physick_table_lists_no_more_than_the_number_keys_reach() {
        assert!(offered_by("physick_table").count() <= 9);
        assert!(offered_by("physick_table").any(|brew| brew.required_level == 0));
    }

    #[test]
    fn a_batch_of_potions_lands_in_the_bag_whole() {
        let batch = named("brew-potion-batch");
        let mut bag = holding(&[(item::DAISY, 5), (item::HERB, 2)]);
        make(batch, &mut bag, 0, || 0.0).expect("brewed");
        assert_eq!(bag.count(|held| held.item == Item::Thing(item::POTION)), 4);
        assert_eq!(bag.count(|held| held.item == Item::Thing(item::DAISY)), 0);
    }

    /// Past what a recipe asks, a body works quicker and now and then turns
    /// out one more, and a hand's gear is never doubled.
    #[test]
    fn a_practised_hand_is_quicker_and_makes_a_spare() {
        let smelt = named("smelt-copper-bar");
        assert!(smelt.secs_at(40) < smelt.secs_at(0));
        let mut bag = holding(&[(item::COPPER_ORE, 1)]);
        let made = make(smelt, &mut bag, 40, || 0.0).expect("smelted");
        assert_eq!(made, vec![(item::COPPER_BAR, 2)]);
        for recipe in recipes() {
            let gear =
                crate::yields::sure(&recipe.action).is_some_and(|(key, _)| garb_of(key).is_some());
            assert!(
                !gear || recipe.practice.spare == 0.0,
                "{} doubles a piece of gear",
                recipe.action
            );
        }
    }

    /// The top of every trade keeps teaching and each level below it has
    /// something that still does, or the climb stalls short of the cap.
    #[test]
    fn no_level_is_left_with_nothing_to_learn_from() {
        let trades: std::collections::BTreeSet<&str> = recipes()
            .iter()
            .map(|recipe| recipe.profession.as_str())
            .collect();
        for trade in trades {
            let rows: Vec<&Recipe> = recipes()
                .iter()
                .filter(|recipe| recipe.profession == trade && recipe.xp > 0)
                .collect();
            for level in 0..=99 {
                assert!(
                    rows.iter().any(|recipe| recipe.xp_at(level) > 0),
                    "{trade} teaches nothing at {level}"
                );
            }
        }
    }

    #[test]
    fn every_recipe_is_made_somewhere_and_pays_something() {
        for recipe in recipes() {
            assert!(!recipe.stations.is_empty(), "{}", recipe.action);
            assert!(
                recipe.binds.is_some() || crate::yields::sure(&recipe.action).is_some(),
                "{} pays nothing for sure",
                recipe.action
            );
        }
    }
}
