from kbve.mc import infobox as ib
from kbve.mc.items import build_block, build_item, category, java, tier
from kbve.mc.sources import Revision

RELEASE = ib.Release("1.21.11", ("Mounts of Mayhem",))
ENCHANTS = [
    {"name": "sharpness", "category": "sharp_weapon"},
    {"name": "protection", "category": "armor"},
    {"name": "unbreaking", "category": "durability"},
]


def test_categories_and_tiers_come_from_the_id():
    assert category("copper_spear") == "weapon"
    assert category("copper_hoe") == "tool"
    assert category("iron_nautilus_armor") == "armor"
    assert category("lime_harness") == "transport"
    assert category("parched_spawn_egg") == "spawn_egg"
    assert tier("copper_sword") == "copper"
    assert tier("shield") is None and tier("iron_chain") == "iron"


def test_the_java_half_of_jebe_is_read():
    assert java("{{jebe|{{hp|5}}|{{hp|6}}}}") == "{{hp|5}}"
    assert java("{{jebe|190|191}}") == "190"


def test_an_item_takes_its_stats_from_minecraft_data_and_the_infobox():
    box = """{{Infobox item
| attackdamage = {{jebe|{{hp|5}}|{{hp|6}}}}
| attackspeed = 1.6
| armor = 4
| armortoughness = 0
}}"""
    sword = {"id": 916, "name": "copper_sword", "displayName": "Copper Sword", "stackSize": 1,
             "maxDurability": 190, "enchantCategories": ["sharp_weapon", "durability"]}
    rec = build_item(sword, Revision("Copper Sword", 1, "", box), ENCHANTS, {}, RELEASE)
    assert rec["damage"] == {"attack_damage": 5, "attack_speed": 1.6}
    assert rec["enchants"] == {"allowed": ["sharpness", "unbreaking"]}
    assert rec["tier"] == "copper" and rec["max_durability"] == 190 and "equipment" not in rec

    plate = {"id": 959, "name": "copper_chestplate", "displayName": "Copper Chestplate", "stackSize": 1}
    rec = build_item(plate, Revision("Copper Chestplate", 1, "", box), ENCHANTS, {}, RELEASE)
    assert rec["equipment"] == {"slot": "chest", "armor_points": 4, "toughness": 0, "knockback_resistance": 0}


def test_a_food_is_filed_as_food():
    apple = {"id": 987, "name": "enchanted_golden_apple", "displayName": "Enchanted Golden Apple", "stackSize": 64}
    foods = {"enchanted_golden_apple": {"foodPoints": 4.0, "saturation": 76.8}}
    rec = build_item(apple, None, ENCHANTS, foods, RELEASE)
    assert rec["category"] == "food" and rec["food"]["nutrition"] == 4


def test_a_disc_is_named_after_its_song():
    disc = {"id": 1, "name": "music_disc_lava_chicken", "displayName": "Music Disc", "stackSize": 1}
    assert build_item(disc, None, [], {}, RELEASE)["display_name"] == "Music Disc — Lava Chicken"


def test_a_block_needing_a_tier_of_pickaxe_is_mined_with_a_pickaxe():
    names = {1: "copper_pickaxe", 2: "stone_pickaxe", 3: "iron_pickaxe", 9: "copper_chest"}
    chest = {"id": 1079, "name": "copper_chest", "displayName": "Copper Chest", "hardness": 3.0,
             "resistance": 6.0, "material": "incorrect_for_wooden_tool", "harvestTools": {"1": True, "2": True},
             "drops": [9], "boundingBox": "block", "diggable": True}
    rec = build_block(chest, names)
    assert rec["best_tool"] == "pickaxe" and rec["required_tool_tier"] == 2
    assert rec["drops"][0]["ref"] == "copper_chest" and rec["material"] == "metal"


def test_a_labelled_rarity_is_read_for_the_named_item():
    from kbve.mc.items import labelled
    text = ("'''Pigstep, otherside, Creator:''' Rare<br>'''Lava Chicken: '''Rare{{only|je|short=1}}<br>"
            "Uncommon{{only|be|short=1}}<br>'''All others:''' Uncommon")
    assert labelled(text, "Lava Chicken", RELEASE) == "rare"
    assert labelled(text, "Tears", RELEASE) == "uncommon"
    assert labelled("Rare", "Enchanted Golden Apple", RELEASE) == "rare"
