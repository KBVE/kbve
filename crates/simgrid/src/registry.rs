//! The npc and item databases read from the baked registry (`kbve_registry`'s
//! `NPCDB` and `ITEMDB`, built from docs/npcdb and docs/itemdb), so a game on
//! simgrid runs on the same rows as everything else. Enums arrive as their proto
//! names, the form `Element::from_proto` and its siblings already parse.

use kbve_proto::kbve::common::v1::Element as PbElement;
use kbve_proto::kbve::item::v1::{Item, ItemRegistry};
use kbve_proto::kbve::npc::v1 as pb;
use prost::Message;

use crate::data::{
    ItemDb, ItemDef, NpcAbility, NpcDb, NpcDef, NpcEquipSlot, NpcEquipment, NpcEvolution,
    NpcFaction, NpcMovepoolEntry, NpcPet, NpcStatChange, NpcStats,
};

fn element(v: Option<i32>) -> String {
    v.and_then(|v| PbElement::try_from(v).ok())
        .filter(|e| *e != PbElement::Unspecified)
        .map(|e| e.as_str_name().to_string())
        .unwrap_or_default()
}

fn name_of<E: TryFrom<i32>>(v: Option<i32>, f: impl Fn(E) -> &'static str) -> String {
    v.and_then(|v| E::try_from(v).ok())
        .map(|e| f(e).to_string())
        .unwrap_or_default()
}

fn ability(a: &pb::NpcAbility) -> NpcAbility {
    NpcAbility {
        id: a.id.clone(),
        name: a.name.clone(),
        power: a.power.unwrap_or_default(),
        pp: a.pp.unwrap_or_default(),
        max_pp: a.max_pp.unwrap_or_default(),
        category: name_of(a.category, |c: pb::MoveCategory| c.as_str_name()),
        element: element(a.element),
        hit_chance: a.hit_chance.unwrap_or_default(),
        priority: a.priority.unwrap_or_default(),
        status_effect: a.status_effect.clone().unwrap_or_default(),
        status_chance: a.status_chance.unwrap_or_default(),
        high_crit: a.high_crit.unwrap_or_default(),
        target: name_of(a.target, |t: pb::MoveTarget| t.as_str_name()),
        recoil_fraction: a.recoil_fraction.unwrap_or_default(),
        drain_fraction: a.drain_fraction.unwrap_or_default(),
        stat_changes: a
            .stat_changes
            .iter()
            .map(|s| NpcStatChange {
                stat: name_of(Some(s.stat), |k: pb::StatKind| k.as_str_name()),
                stages: s.stages,
                target: name_of(s.target, |t: pb::MoveTarget| t.as_str_name()),
                chance: s.chance.unwrap_or_default(),
            })
            .collect(),
    }
}

fn npc(n: &pb::Npc) -> NpcDef {
    let s = n.stats.unwrap_or_default();
    NpcDef {
        ref_id: n.r#ref.clone(),
        name: n.name.clone(),
        level: n.level,
        element: element(n.element),
        stats: NpcStats {
            hp: s.hp,
            max_hp: s.max_hp,
            attack: s.attack,
            defense: s.defense,
            speed: s.speed,
            special_attack: s.special_attack.unwrap_or_default(),
            special_defense: s.special_defense.unwrap_or_default(),
        },
        equipment: n.equipment.as_ref().map(|e| NpcEquipment {
            equipped: e
                .equipped
                .iter()
                .map(|slot| NpcEquipSlot {
                    item_ref: slot.item_ref.clone(),
                })
                .collect(),
        }),
        faction: n.faction.as_ref().map(|f| NpcFaction {
            faction_id: f.faction_id.clone(),
        }),
        shop_items: n.shop_items.clone(),
        abilities: n.abilities.iter().map(ability).collect(),
        pet: n.pet.as_ref().map(|p| NpcPet {
            catchable: p.catchable,
            capture_rate: p.capture_rate.unwrap_or_default(),
            growth_rate: name_of(p.growth_rate, |g: pb::GrowthRate| g.as_str_name()),
            base_xp_yield: p.base_xp_yield.unwrap_or_default(),
            base_friendship: p.base_friendship.unwrap_or_default(),
            gender_ratio: p.gender_ratio,
            secondary_element: element(p.secondary_element),
            movepool: p
                .movepool
                .iter()
                .map(|m| NpcMovepoolEntry {
                    level: m.level.max(0) as u32,
                    ability_id: m.ability_id.clone(),
                })
                .collect(),
            evolutions: p
                .evolutions
                .iter()
                .map(|e| NpcEvolution {
                    evolves_to_ref: e.evolves_to_ref.clone(),
                    level: e.level.map(|l| l.max(0) as u32),
                    item_ref: e.item_ref.clone(),
                    condition: e.condition.clone(),
                })
                .collect(),
        }),
    }
}

fn item(i: &Item) -> ItemDef {
    ItemDef {
        ref_id: i.r#ref.clone(),
        name: i.name.clone(),
        stackable: i.stackable.unwrap_or_default(),
        consumable: i.consumable.unwrap_or_default(),
        buy_price: i.buy_price.unwrap_or_default().max(0) as u32,
        sell_price: i.sell_price.unwrap_or_default().max(0) as u32,
    }
}

impl NpcDb {
    /// From an encoded `kbve.npc.v1.NpcRegistry`, as `kbve_registry::NPCDB`.
    pub fn from_registry(bytes: &[u8]) -> Result<Self, prost::DecodeError> {
        let reg = pb::NpcRegistry::decode(bytes)?;
        Ok(NpcDb {
            npcs: reg.npcs.iter().map(npc).collect(),
        })
    }
}

impl ItemDb {
    /// From an encoded `kbve.item.v1.ItemRegistry`, as `kbve_registry::ITEMDB`.
    pub fn from_registry(bytes: &[u8]) -> Result<Self, prost::DecodeError> {
        let reg = ItemRegistry::decode(bytes)?;
        Ok(ItemDb {
            items: reg.items.iter().map(item).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_carries_the_rows_a_town_spawns() {
        let npcs = NpcDb::from_registry(kbve_registry::NPCDB).expect("npcdb decodes");
        for r in ["cleric", "crystal-bat", "goblin", "merchant", "soldier"] {
            assert!(npcs.get(r).is_some(), "{r} missing from the npc registry");
        }
        let goblin = npcs.get("goblin").unwrap();
        assert!(goblin.is_hostile());
        assert!(goblin.stats.hp > 0);
        assert!(!npcs.get("cleric").unwrap().is_hostile());
        let stock = &npcs.get("merchant").unwrap().shop_items;
        assert!(
            stock.iter().any(|s| s == "potion"),
            "merchant sells potions: {stock:?}"
        );

        let items = ItemDb::from_registry(kbve_registry::ITEMDB).expect("itemdb decodes");
        let potion = items.get("potion").expect("potion item");
        assert!(potion.consumable && potion.stackable && potion.buy_price > 0);
        assert!(items.get("coin").is_some());
    }

    #[test]
    fn enums_come_through_as_the_names_simgrid_parses() {
        let npcs = NpcDb::from_registry(kbve_registry::NPCDB).unwrap();
        let named = npcs
            .npcs
            .iter()
            .flat_map(|n| n.abilities.iter())
            .find(|a| !a.category.is_empty())
            .expect("some ability has a category");
        assert!(
            named.category.starts_with("MOVE_CATEGORY_"),
            "{}",
            named.category
        );
    }

    #[test]
    fn truncated_registries_fail_instead_of_silently_emptying_the_database() {
        let truncated = [0x0a, 0x02, 0x01];
        assert!(NpcDb::from_registry(&truncated).is_err());
        assert!(ItemDb::from_registry(&truncated).is_err());
        assert!(NpcDb::from_registry(&[]).unwrap().npcs.is_empty());
        assert!(ItemDb::from_registry(&[]).unwrap().items.is_empty());
    }

    #[test]
    fn negative_prices_do_not_wrap_and_explicit_flags_survive_decode() {
        let registry = ItemRegistry {
            items: vec![Item {
                r#ref: "test".into(),
                buy_price: Some(-1),
                sell_price: Some(i32::MIN),
                consumable: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        };
        let items = ItemDb::from_registry(&registry.encode_to_vec()).unwrap();
        let row = items.get("test").unwrap();
        assert_eq!((row.buy_price, row.sell_price), (0, 0));
        assert!(row.consumable);
        assert!(!row.stackable);
    }

    #[test]
    fn unknown_enum_values_and_negative_pet_levels_have_safe_defaults() {
        let registry = pb::NpcRegistry {
            npcs: vec![pb::Npc {
                r#ref: "pet".into(),
                element: Some(i32::MAX),
                abilities: vec![pb::NpcAbility {
                    category: Some(i32::MAX),
                    ..Default::default()
                }],
                pet: Some(pb::PetInfo {
                    movepool: vec![pb::PetMovepoolEntry {
                        level: -1,
                        ..Default::default()
                    }],
                    evolutions: vec![
                        pb::PetEvolution {
                            level: Some(-2),
                            ..Default::default()
                        },
                        pb::PetEvolution::default(),
                    ],
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        let npcs = NpcDb::from_registry(&registry.encode_to_vec()).unwrap();
        let row = npcs.get("pet").unwrap();
        assert!(row.element.is_empty());
        assert!(row.abilities[0].category.is_empty());
        let pet = row.pet.as_ref().unwrap();
        assert_eq!(pet.movepool[0].level, 0);
        assert_eq!(pet.evolutions[0].level, Some(0));
        assert_eq!(pet.evolutions[1].level, None);
    }
}
