//! Holds the game's twinned tables to the `.mdx` frontmatter in `docs/`.
//! Tests only: `docs/` is not shipped, and the runtime path is the generated JSON.
//!
//! Not a YAML library, to keep a test-only dependency out of the manifest. What
//! it cannot read (anchors, multi-line blocks) reads as absent.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// `None` in a packaging build, which takes the crate without the docs; tests
/// then pass quietly.
fn tables() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs");
    root.exists().then_some(root)
}

/// One row's frontmatter, nested keys joined with a dot (`spell.spell_ref`).
#[derive(Debug, Default)]
pub struct Row(HashMap<String, String>);

fn unquote(value: &str) -> String {
    value.trim().trim_matches(['\'', '"']).to_string()
}

impl Row {
    pub fn read(table: &str, slug: &str) -> Option<Row> {
        let text = std::fs::read_to_string(Row::find(table, slug)?).ok()?;
        Some(Row::parse(&text))
    }

    /// Searches one level down too: `professiondb` files sit in a folder per
    /// profession, which callers should not need to know.
    fn find(table: &str, slug: &str) -> Option<PathBuf> {
        let root = tables()?.join(table);
        let flat = root.join(format!("{slug}.mdx"));
        if flat.exists() {
            return Some(flat);
        }
        std::fs::read_dir(root)
            .ok()?
            .filter_map(Result::ok)
            .map(|under| under.path().join(format!("{slug}.mdx")))
            .find(|under| under.exists())
    }

    pub fn exists(table: &str, slug: &str) -> bool {
        Row::find(table, slug).is_some()
    }

    /// List items are numbered (`outputs.0.item_ref`) so a later item cannot
    /// shadow an earlier one.
    fn parse(text: &str) -> Row {
        let mut held = HashMap::new();
        let Some(front) = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split("\n---").next())
        else {
            return Row(held);
        };

        let mut parent: Option<String> = None;
        let mut item: Option<usize> = None;
        let mut next = 0usize;
        // A block inside a block (`equipment.bonuses.armor`), kept as its own
        // level so it cannot collide with a field of the outer block.
        let mut inner: Option<(String, usize)> = None;
        for line in front.lines() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let indent = line.len() - line.trim_start().len();

            if let Some(rest) = line.trim_start().strip_prefix('-') {
                inner = None;
                let Some(open) = parent.clone() else {
                    continue;
                };
                let rest = rest.trim();
                let at = next;
                item = Some(at);
                next += 1;

                // A flow mapping: `- { kind: 'apply', stacks: 1 }`.
                if let Some(inner) = rest.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
                    for pair in inner.split(',') {
                        if let Some((key, value)) = pair.split_once(':') {
                            held.insert(format!("{open}.{at}.{}", key.trim()), unquote(value));
                        }
                    }
                    item = None;
                    continue;
                }
                match rest.split_once(':') {
                    Some((key, value)) if !value.trim().is_empty() => {
                        held.insert(format!("{open}.{at}.{}", key.trim()), unquote(value));
                    }
                    _ => {
                        held.insert(format!("{open}.{at}"), unquote(rest));
                        item = None;
                    }
                }
                continue;
            }

            let Some((key, value)) = line.trim().split_once(':') else {
                continue;
            };
            let key = key.trim();
            let value = unquote(value);

            if inner.as_ref().is_some_and(|(_, at)| indent <= *at) {
                inner = None;
            }

            if indent == 0 {
                parent = value.is_empty().then(|| key.to_string());
                item = None;
                inner = None;
                next = 0;
                if !value.is_empty() {
                    held.insert(key.to_string(), value);
                }
                continue;
            }
            if value.is_empty() {
                // A block inside a list item (`messages:`) is prose; skip it.
                if item.is_none() && parent.is_some() {
                    inner = Some((key.to_string(), indent));
                }
                continue;
            }
            match (&parent, &inner, item) {
                (Some(parent), _, Some(at)) => held.insert(format!("{parent}.{at}.{key}"), value),
                (Some(parent), Some((inner, _)), None) => {
                    held.insert(format!("{parent}.{inner}.{key}"), value)
                }
                (Some(parent), None, None) => held.insert(format!("{parent}.{key}"), value),
                (None, _, _) => held.insert(key.to_string(), value),
            };
        }
        Row(held)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }

    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key)?.parse().ok()
    }

    pub fn float(&self, key: &str) -> Option<f32> {
        self.get(key)?.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actor::fauna::bird::SPECIES;
    use crate::actor::fauna::turtle::{SNAP_HURTS, TURTLE_STATS};
    use crate::actor::fauna::worm::{BITE_HURTS, WORM_STATS, WORM_VENOM};
    use crate::actor::player::PLAYER_STATS;
    use crate::actor::spell::{SPELLS, Spell};
    use crate::actor::stats::Stats;
    use crate::actor::status::Status;
    use crate::scenery::flora::FLOWERS;
    use crate::scenery::spoils::{Material, STONE_PER_ROCK, worth_of};
    use crate::scenery::tree::Bulk;
    use crate::ui::inventory::PICKED;
    use crate::world::chunk::TILE_SIZE;
    use crate::world::terrain::Footing;

    /// An item's row, by the filename `docs/itemdb` keeps it under.
    fn slug(key: rareicon_world::items::ItemKey) -> &'static str {
        rareicon_world::items::get(key).r#ref.as_str()
    }

    /// A stat the row leaves out is skipped; most rows omit mana.
    fn same_creature(said: &str, row: &Row, sheet: Stats) {
        let whole = [
            ("hp", sheet.hp),
            ("max_hp", sheet.max_hp),
            ("attack", sheet.attack),
            ("defense", sheet.defense),
            ("speed", sheet.speed),
            ("mp", sheet.mp),
            ("max_mp", sheet.max_mp),
            ("ep", sheet.ep),
            ("max_ep", sheet.max_ep),
            ("armor", sheet.armor),
            ("strength", sheet.strength),
            ("agility", sheet.agility),
            ("intelligence", sheet.intelligence),
            ("will", sheet.will.unwrap_or_default()),
            ("charisma", sheet.charisma),
            ("rage", sheet.rage),
            ("max_rage", sheet.max_rage),
        ];
        for (field, here) in whole {
            let Some(there) = row.int(&format!("stats.{field}")) else {
                continue;
            };
            assert_eq!(
                here, there,
                "{said}: the game says {field} is {here} and the tables say {there}"
            );
        }

        let fractions = [
            ("move_speed", sheet.move_speed),
            ("hp_regen", sheet.hp_regen),
            ("mp_regen", sheet.mp_regen),
            ("ep_regen", sheet.ep_regen),
        ];
        for (field, here) in fractions {
            let Some(there) = row.float(&format!("stats.{field}")) else {
                continue;
            };
            assert!(
                (here - there).abs() < f32::EPSILON,
                "{said}: the game says {field} is {here} and the tables say {there}"
            );
        }
    }

    #[test]
    fn every_bird_species_matches_its_row() {
        for species in SPECIES {
            let Some(row) = Row::read("npcdb", species.slug()) else {
                continue;
            };
            same_creature(species.name(), &row, species.stats());
            assert_eq!(
                row.get("name"),
                Some(species.name()),
                "{} is called something else in the tables",
                species.slug()
            );
            // Birds never attack.
            assert_eq!(row.int("stats.attack"), Some(0));
        }
    }

    #[test]
    fn the_worm_matches_its_row() {
        let Some(row) = Row::read("npcdb", "garden-worm") else {
            return;
        };
        same_creature("garden worm", &row, *WORM_STATS);
    }

    #[test]
    fn the_turtle_matches_its_row() {
        let Some(row) = Row::read("npcdb", "box-turtle") else {
            return;
        };
        same_creature("box turtle", &row, *TURTLE_STATS);
        // The shell's armour is lent only while shut (`fauna::turtle::plate`).
        assert_eq!(
            row.int("stats.armor"),
            Some(0),
            "the turtle wears its shell in the tables, where it is lent"
        );
        assert_eq!(
            row.int("abilities.0.damage"),
            Some(crate::actor::stats::in_points(*SNAP_HURTS) as i32),
            "the snap lands for a different number in the tables"
        );
    }

    /// The game pours by the baked row; this holds the bake to the table.
    #[test]
    fn a_drink_pours_what_its_row_promises() {
        use crate::actor::drink::Drink;

        for what in Drink::ALL {
            let Some(row) = Row::read("itemdb", slug(what.key())) else {
                continue;
            };
            let back = what.restores();
            assert_eq!(
                row.get("name"),
                Some(what.name()),
                "{} is called something else in the tables",
                slug(what.key())
            );
            assert_eq!(
                row.int("bonuses.health"),
                Some(back.health as i32),
                "{} heals a different amount in the tables",
                slug(what.key())
            );
            assert_eq!(
                row.int("bonuses.energy"),
                Some(back.energy as i32),
                "{} restores different energy in the tables",
                slug(what.key())
            );
            assert_eq!(
                row.get("stackable"),
                Some(if what.stacks() { "true" } else { "false" }),
                "{} stacks one way in the bag and the other in the tables",
                slug(what.key())
            );
            assert_eq!(
                row.float("cooldown"),
                Some(what.cooldown()),
                "{} cools down at a different rate in the tables",
                slug(what.key())
            );
        }
    }

    /// Many `itemdb` consumables carry bonuses the game lacks (`morale`,
    /// `focus`); none of those may enter `Drink::ALL`.
    #[test]
    fn a_drink_asks_for_nothing_the_game_does_not_have() {
        use crate::actor::drink::Drink;

        // The whole of `actor::vitals`.
        const POURABLE: [&str; 4] = ["health", "mana", "energy", "rage"];

        for what in Drink::ALL {
            let Some(path) = Row::find("itemdb", slug(what.key())) else {
                continue;
            };
            let text = std::fs::read_to_string(path).expect("a drink's own row");
            let Some((_, rest)) = text.split_once("bonuses:") else {
                continue;
            };
            for line in rest.lines().skip(1) {
                if !line.starts_with(' ') && !line.starts_with('\t') {
                    break;
                }
                let Some((key, _)) = line.trim().split_once(':') else {
                    continue;
                };
                assert!(
                    POURABLE.contains(&key),
                    "{} promises {key}, which nothing in this game can give",
                    slug(what.key())
                );
            }
        }
    }

    #[test]
    fn the_player_matches_the_row_every_creature_is_balanced_against() {
        let Some(row) = Row::read("npcdb", "adventurer") else {
            return;
        };
        same_creature("adventurer", &row, *PLAYER_STATS);
    }

    #[test]
    fn every_flower_in_the_meadow_has_a_row_in_the_tables() {
        for flower in FLOWERS {
            assert!(
                Row::exists("itemdb", slug(flower.key)) || tables().is_none(),
                "{} is picked in the game and is in no table",
                slug(flower.key)
            );
        }
    }

    #[test]
    fn everything_the_world_breaks_into_has_a_row() {
        if tables().is_none() {
            return;
        }
        for what in Material::ALL {
            let row = Row::read("itemdb", slug(what.key())).expect("a material without a row");
            assert_eq!(
                row.get("stackable"),
                Some("true"),
                "{} does not stack in the tables, and does in the bag",
                what.name()
            );
        }
    }

    #[test]
    fn what_the_scenery_would_yield_is_a_row_that_exists() {
        if tables().is_none() {
            return;
        }
        assert!(
            Row::exists("itemdb", crate::scenery::stone::YIELD),
            "a broken stone would become {}, which is in no table",
            crate::scenery::stone::YIELD
        );
        for slug in crate::scenery::tree::YIELDS {
            assert!(
                Row::exists("itemdb", slug),
                "a felled tree would become {slug}, which is in no table"
            );
        }
    }

    #[test]
    fn no_two_flowers_claim_the_same_row() {
        let mut keys: Vec<_> = FLOWERS.iter().map(|flower| flower.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), FLOWERS.len());
    }

    #[test]
    fn every_spell_matches_its_row() {
        // Costs come from `kbve_registry::SPELLDB`; this catches a row edited
        // without regenerating it.
        for spell in SPELLS {
            let Some(row) = Row::read("spelldb", spell.slug()) else {
                continue;
            };
            assert_eq!(row.get("name"), Some(spell.name()));
            assert_eq!(
                row.int("mana_cost"),
                Some(spell.mana() as i32),
                "{} costs a different amount in the tables",
                spell.name()
            );
            assert_eq!(
                row.int("cooldown_ms"),
                Some((spell.cooldown() * 1000.0) as i32),
                "{} cools down at a different rate in the tables",
                spell.name()
            );
            assert_eq!(
                row.int("power"),
                Some(spell.power()),
                "{} is a different strength in the tables",
                spell.name()
            );
            assert_eq!(
                row.int("duration_ms"),
                Some((spell.minutes() * 60_000.0) as i32),
                "{} lasts a different span in the tables",
                spell.name()
            );
        }
    }

    #[test]
    fn every_spell_the_game_casts_is_in_the_baked_registry() {
        // A slug with no row panics the first time its key is pressed.
        for spell in SPELLS {
            assert!(
                !spell.name().is_empty() && spell.name() != "Unknown",
                "{} has no row in the baked registry",
                spell.slug()
            );
        }
    }

    #[test]
    fn the_venom_a_bolt_carries_is_weak_enough_for_the_ward_to_swallow() {
        use crate::actor::blessing::WARDED_AGAINST;

        assert!(
            Spell::VenomBolt.power() > 0,
            "a bolt that poisons for nothing is not a poison"
        );
        assert!(
            Spell::VenomBolt.power() as u8 <= WARDED_AGAINST,
            "the ward no longer turns aside the weakest venom there is"
        );
    }

    #[test]
    fn a_thrown_spell_outranges_a_swing_and_a_worn_one_has_no_range() {
        use crate::scenery::harvest::REACH;

        let thrown = Spell::VenomBolt.reach();
        assert!(
            thrown > REACH,
            "a bolt reaches {thrown}, no further than an arm at {REACH}"
        );
        assert!(Spell::VenomBolt.flies(), "the bolt is not thrown at all");
        assert!(!Spell::HolyShield.flies(), "a blessing can miss");
    }

    #[test]
    fn every_spell_is_cast_from_an_item_that_names_it_back() {
        for spell in SPELLS {
            let Some(row) = Row::read("itemdb", slug(spell.rune_key())) else {
                continue;
            };
            assert_eq!(
                row.get("spell.spell_ref"),
                Some(spell.slug()),
                "{} is cast from {}, which casts something else",
                spell.name(),
                slug(spell.rune_key())
            );
            assert_eq!(row.get("consumable"), Some("true"), "the rune is not spent");
            assert_eq!(
                row.int("spell.mana_cost"),
                Some(spell.mana() as i32),
                "the rune and the spell disagree about the mana"
            );
        }
    }

    #[test]
    fn the_rune_in_the_bag_is_the_rune_in_the_tables() {
        let Some(row) = Row::read("itemdb", slug(Spell::HolyShield.rune_key())) else {
            return;
        };
        assert_eq!(row.get("name"), Some(Spell::HolyShield.rune_name()));
    }

    #[test]
    fn every_footing_underfoot_is_a_tile_in_the_registry() {
        if tables().is_none() {
            return;
        }
        for footing in Footing::ALL {
            let row = Row::read("tiledb", footing.slug())
                .unwrap_or_else(|| panic!("{} is underfoot and in no table", footing.name()));
            assert_eq!(
                row.int("tile_size"),
                Some(TILE_SIZE as i32),
                "{} is a different size in the tables",
                footing.name()
            );
            // Water too: bodies wade it.
            assert_ne!(
                row.get("collides"),
                Some("true"),
                "{} disagrees with the tables about being walkable",
                footing.name()
            );
        }
    }

    #[test]
    fn no_two_footings_claim_the_same_tile() {
        let mut slugs: Vec<&str> = Footing::ALL.iter().map(|f| f.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), Footing::ALL.len());
    }

    #[test]
    fn everything_standing_in_the_world_is_a_node_in_the_registry() {
        // A standing thing is a `mapdb` node, distinct from the `itemdb` item it
        // leaves (`boulder` vs `stone`).
        if tables().is_none() {
            return;
        }
        for flower in FLOWERS {
            let row = Row::read("mapdb", flower.node).unwrap_or_else(|| {
                panic!("{} grows in the world and has no node", slug(flower.key))
            });
            assert_eq!(row.get("type"), Some("resource_node"));
            assert_eq!(
                row.get("interactable"),
                Some("true"),
                "{} cannot be interacted with according to the tables",
                slug(flower.key)
            );
        }
        let stone = Row::read("mapdb", crate::scenery::stone::NODE).expect("a stone with no node");
        assert_eq!(stone.get("type"), Some("resource_node"));
    }

    #[test]
    fn every_kind_of_tree_is_a_node_in_the_registry() {
        if tables().is_none() {
            return;
        }
        for node in ["sapling", "oak-tree", "elm-tree"] {
            let row = Row::read("mapdb", node).unwrap_or_else(|| panic!("no node for {node}"));
            assert_eq!(row.get("type"), Some("resource_node"));
            assert_eq!(
                row.get("destructible"),
                Some("true"),
                "{node} cannot be felled"
            );
        }
    }

    #[test]
    fn every_node_the_game_stands_on_points_at_work_that_exists() {
        // node -> profession action -> item; a dangling ref is a resource
        // nobody can gather, and the tables themselves never flag it.
        if tables().is_none() {
            return;
        }
        let nodes: Vec<&str> = FLOWERS
            .iter()
            .map(|flower| flower.node)
            .chain([
                crate::scenery::stone::NODE,
                "sapling",
                "oak-tree",
                "elm-tree",
            ])
            .collect();

        for node in nodes {
            let row = Row::read("mapdb", node).unwrap_or_else(|| panic!("no node for {node}"));
            let Some(action) = row.get("profession_action_ref") else {
                continue;
            };
            let work = Row::read("professiondb", action)
                .unwrap_or_else(|| panic!("{node} is harvested by {action}, which does not exist"));
            assert_eq!(
                work.get("ref"),
                Some(action),
                "{action} is filed under a name it does not answer to"
            );
            // Every action has exactly one output today.
            let item = work
                .get("outputs.0.item_ref")
                .unwrap_or_else(|| panic!("{action} produces nothing"));
            assert!(
                Row::exists("itemdb", item),
                "{action} yields {item}, which is in no table"
            );
        }
    }

    #[test]
    fn what_a_node_pays_in_the_tables_is_what_it_pays_in_the_world() {
        if tables().is_none() {
            return;
        }
        let pays = |node: &str| -> i32 {
            Row::read("mapdb", node)
                .unwrap_or_else(|| panic!("no node for {node}"))
                .int("harvest_yield")
                .unwrap_or_else(|| panic!("{node} does not say what it pays"))
        };

        for flower in FLOWERS {
            assert_eq!(
                pays(flower.node),
                PICKED as i32,
                "{} pays differently in the tables",
                flower.node
            );
        }
        assert_eq!(pays(crate::scenery::stone::NODE), STONE_PER_ROCK as i32);

        // A tree node covers two ages (`Rooted::node`) and states what a young
        // one pays; the tables cannot express a veteran's better yield.
        assert_eq!(pays("sapling"), worth_of(Bulk::Sapling) as i32);
        for grown in ["elm-tree", "oak-tree"] {
            assert_eq!(
                pays(grown),
                worth_of(Bulk::Young) as i32,
                "{grown} pays differently in the tables"
            );
        }
        assert!(
            worth_of(Bulk::Old) > worth_of(Bulk::Young),
            "the node understating a veteran is the premise of the row above"
        );
    }

    /// `None` in a packaging build, like [`tables`].
    fn schemas() -> Option<PathBuf> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../schemas/proto/kbve");
        root.exists().then_some(root)
    }

    #[test]
    fn every_status_the_game_applies_is_one_the_protos_codify() {
        // A status outside the enum decodes to UNSPECIFIED and silently does
        // nothing.
        let Some(schemas) = schemas() else {
            return;
        };
        let proto = std::fs::read_to_string(schemas.join("item/v1/item.proto"))
            .expect("the item schema is where it has always been");
        let kinds = proto
            .split_once("enum StatusEffectKind {")
            .expect("the protos still codify statuses")
            .1
            .split_once('}')
            .expect("the enum closes")
            .0;

        for status in Status::ALL {
            assert!(
                kinds.contains(&format!("{} =", status.kind())),
                "{} says it is {}, which the protos do not codify",
                status.slug(),
                status.kind()
            );
        }
    }

    #[test]
    fn no_two_statuses_share_a_spelling() {
        let mut slugs: Vec<&str> = Status::ALL.iter().map(|what| what.slug()).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), Status::ALL.len(), "two statuses read the same");
    }

    #[test]
    fn the_worm_bites_and_poisons_in_the_tables_as_it_does_in_the_game() {
        if tables().is_none() {
            return;
        }
        let row = Row::read("npcdb", "garden-worm").expect("the worm has a row");
        assert_eq!(
            row.get("abilities.0.id"),
            Some("attack"),
            "the worm's first ability is not its bite"
        );
        assert_eq!(
            row.int("abilities.0.damage"),
            // The row is in points; the game counts tenths (`stats::SCALE`).
            Some(crate::actor::stats::in_points(*BITE_HURTS) as i32),
            "the bite lands for a different number in the tables"
        );
        assert_eq!(
            row.get("abilities.0.status_effect"),
            Some(Status::Poisoned.slug()),
            "the worm's bite carries no venom in the tables"
        );
        assert_eq!(
            row.int("abilities.0.status_power"),
            Some(*WORM_VENOM as i32),
            "the venom is a different strength in the tables"
        );
        assert_eq!(row.float("abilities.0.status_chance"), Some(1.0));
    }

    #[test]
    fn the_spell_and_the_rune_name_the_ward_the_blessing_leaves() {
        // The rune is what a consumer reads when the item is used outside a cast.
        if tables().is_none() {
            return;
        }
        let spell = Row::read("spelldb", Spell::HolyShield.slug()).expect("the spell has a row");
        assert_eq!(
            spell.get("status_ref"),
            Some(Status::Shielded.slug()),
            "the spell leaves a status the game does not have"
        );

        let rune =
            Row::read("itemdb", slug(Spell::HolyShield.rune_key())).expect("the rune has a row");
        assert_eq!(
            rune.get("use_effects.0.type"),
            Some("apply_effect"),
            "using the rune does something other than warding"
        );
        assert_eq!(
            rune.get("use_effects.0.status_effect"),
            Some(Status::Shielded.slug()),
            "the rune applies a status the spell does not"
        );
    }

    #[test]
    fn the_reader_understands_the_shape_these_tables_are_written_in() {
        // Every other test skips a missing row, so they would pass vacuously
        // if the parser returned nothing.
        let row = Row::parse(
            "---\nref: 'thing'\nlevel: 2\nstats:\n  hp: 5\n  move_speed: 0.45\nspell:\n  \
             spell_ref: 'holy-shield'\nlist:\n  - one\n  - two\nworks:\n  - id: first\n    \
             pay: 3\n  - id: second\n    pay: 9\nuses:\n  - { kind: 'apply', stacks: 1 }\n\
             name: Thing\n---\nbody: not a key\n",
        );
        assert_eq!(row.get("ref"), Some("thing"));
        assert_eq!(row.int("level"), Some(2));
        assert_eq!(row.int("stats.hp"), Some(5));
        assert_eq!(row.float("stats.move_speed"), Some(0.45));
        assert_eq!(row.get("spell.spell_ref"), Some("holy-shield"));
        assert_eq!(row.get("name"), Some("Thing"));
        assert_eq!(row.get("body"), None, "it read the prose under the fence");

        assert_eq!(row.get("list.0"), Some("one"));
        assert_eq!(row.get("list.1"), Some("two"));
        assert_eq!(row.get("works.0.id"), Some("first"));
        assert_eq!(row.int("works.0.pay"), Some(3));
        assert_eq!(row.get("works.1.id"), Some("second"));
        assert_eq!(row.int("works.1.pay"), Some(9));
        assert_eq!(row.get("works.pay"), None, "an item leaked into its block");

        assert_eq!(row.get("uses.0.kind"), Some("apply"));
        assert_eq!(row.int("uses.0.stacks"), Some(1));
    }

    #[test]
    fn the_tables_are_actually_being_read() {
        let Some(_) = tables() else {
            return;
        };
        let row = Row::read("npcdb", "adventurer").expect("the player has a row");
        assert_eq!(row.int("stats.max_hp"), Some(PLAYER_STATS.max_hp));
    }
}
