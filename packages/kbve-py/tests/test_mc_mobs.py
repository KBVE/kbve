from kbve.mc import infobox as ib
from kbve.mc import wikitext as w
from kbve.mc.mobs import Resolver, render
from kbve.mc.sources import Revision

RELEASE = ib.Release("1.21.11", ("Mounts of Mayhem",))

FOX = """{{Infobox entity
| health = {{hp|10}}
| behavior = Passive (wild or trusting) <br>Neutral (trusting a different player)
| mobtype = {{EntityLink|Animal}}
| damage = Easy and Normal: {{hp|2}}<br>Hard: {{hp|3}}
| speed = 0.3
| spawn = {{BiomeLink|Grove}} <br> {{BiomeLink|Taiga}}
| usableitems = {{drop|Item|Sweet Berries}}
{{drop|Item|Lead}}
}}
A '''fox''' is a [[neutral mob]] found in [[taiga]]s.
"""


def test_infobox_params_keep_nested_templates_whole():
    p = w.params(w.template(FOX, "Infobox entity"))
    assert p["health"] == "{{hp|10}}"
    assert "{{drop|Item|Lead}}" in p["usableitems"]


def test_easy_and_normal_share_one_attack():
    p = w.params(w.template(FOX, "Infobox entity"))
    (attack,) = ib.attacks(p["damage"], RELEASE)
    assert attack.spans == {"easy": (2, 2), "normal": (2, 2), "hard": (3, 3)}


def test_a_mob_neutral_under_any_condition_is_neutral():
    assert ib.kind("Passive (wild)<br>Neutral (trusting another)", "") == "neutral"
    assert ib.kind("Hostile<br>Passive (no bow)", "") == "hostile"
    assert ib.kind("Hostile", "The '''wither''' is a [[boss mob]].") == "boss"


def test_bedrock_sections_and_lines_are_not_read():
    damage = (
        "'''Melee:'''<br>Easy: {{hp|2.5}}<br>Normal: {{hp|3}}<br>Hard: {{hp|4.5}}<br>"
        "{{ItemLink|Trident}}:{{only|bedrock|short=y}}<br>"
        "Easy: {{hp|6.5}}<br>Normal: {{hp|11}}<br>Hard: {{hp|16.5}}<br>"
        "<hr>'''Ranged:'''<br>{{ItemLink|Trident}}:<br>'''{{IN|Java}}:'''<br>Easy: {{hp|5}}<br>Normal: {{hp|8}}<br>"
        "Hard: {{hp|12}}<br>'''{{IN|Bedrock}}:'''<br>Always {{hp|8}}"
    )
    got = {a.kind: a.spans for a in ib.attacks(damage, RELEASE)}
    assert got == {
        "melee": {"easy": (2.5, 2.5), "normal": (3, 3), "hard": (4.5, 4.5)},
        "ranged: trident": {"easy": (5, 5), "normal": (8, 8), "hard": (12, 12)},
    }
    wither = "'''{{JE}}:'''<br>\n{{hp|300}}<br>\n'''{{BE}}:'''<br>\nEasy: {{hp|300}}<br>\nHard: {{hp|600}}"
    assert ib.single_value(wither, RELEASE) == (300, 300)


def test_a_range_is_a_span_and_labelled_values_are_left_out():
    assert ib.single_value("{{hp|15|mob=1}} to {{hp|30|mob=1}}", RELEASE) == (15, 30)
    assert ib.single_value("'''Wild:''' {{hp|8}}<br>'''Tamed:''' {{hp|40}}", RELEASE) is None
    assert ib.single_value("Uncracked: {{hp|100}}<br>Low cracked: {{hp|75}}", RELEASE) is None
    assert ib.bare_number("5.612 blocks/sec", RELEASE) is None
    assert ib.bare_number("0.3<!--Walking: 0.24-->", RELEASE) == 0.3
    assert ib.percent("70%{{only|java|short=1}}<br>50%{{only|bedrock|short=1}}", RELEASE) == 0.7


def test_the_servers_release_counts_as_out_and_what_it_replaced_as_gone():
    health = "{{hp|15|mob=1}}{{until|Mounts of Mayhem}}<br>{{hp|25|mob=1}}{{upcoming|Mounts of Mayhem}}"
    assert ib.single_value(health, RELEASE) == (25, 25)
    assert not RELEASE.holds("{{upcoming|Chase the Skies 2}}")


DROPS = """== Drops ==
=== On death ===
{{DropTable
|{{DropLine|name=Rotten Flesh|quantity=0-2|lootingquantity=0-1|notes=until}}
|{{DropLine|name=Rotten Flesh|quantity=2-3|lootingquantity=0-1|notes=upcoming}}
|{{DropLine|name=Coal|edition=bedrock|quantity=0-1}}
|{{DropLine|name=Coal|edition=java|quantity=-1-1}}
|{{DropLine|name=Iron Ingot|notes=player_or_pet|dropchance=0.025}}
|notes=
until.java = {{until|je 1.21.11}}
upcoming.java = {{upcoming|je 1.21.11}}
until.bedrock = {{until|be 1.21.130}}
}}

== Behavior ==
"""


def test_drop_rows_follow_the_release_and_the_java_edition():
    got = [(d.name, d.count, d.condition) for d in ib.drops(DROPS, RELEASE)]
    assert got == [
        ("Rotten Flesh", (2, 3), None),
        ("Coal", (0, 1), None),
        ("Iron Ingot", None, "killed by a player or tamed wolf; 2.5% chance"),
    ]


def test_linked_names_skip_groups_and_bedrock_lines():
    text = "{{drop|Item|Lead}}<br>{{drop|Item|id=Dyes|Dye}}<br>{{drop|Item|Bucket}}{{only|bedrock|short=1}}"
    assert ib.linked(text, RELEASE, ("drop",)) == ["Lead"]


def test_names_resolve_to_refs_with_pages_only():
    r = Resolver({"rabbit_foot": "Rabbit's Foot", "lead": "Lead", "sweet_berries": "Sweet Berries"})
    assert r.ref("Sweet Berries") == "sweet_berries"
    assert r.ref("Rabbit's Foot") == "rabbit_foot"
    assert r.ref("Wool") is None


def test_a_record_renders_as_frontmatter_in_field_order():
    rec = {
        "id": 54, "ref": "fox", "slug": "fox", "display_name": "Fox", "kind": "neutral",
        "max_health": {"min": 10, "max": 10}, "armor": None, "width": 0.6, "height": 0.7,
        "spawn_biomes": [], "data_version": "1.21.11",
        "wiki": {"url": Revision("Fox", 3307113, "", "").url, "revision_id": 3307113, "fetched_at": "2026-12-14"},
    }
    text = render(rec)
    assert text.startswith("---\ntitle: Fox\n")
    assert "armor" not in text and "spawn_biomes" not in text
    body = text.split("mc_mob:\n", 1)[1]
    assert body.index("kind:") < body.index("max_health:") < body.index("width:") < body.index("wiki:")
    assert "https://minecraft.wiki/w/Fox?oldid=3307113" in text
    assert text.endswith("<MCMobPanel data={frontmatter.mc_mob} />\n")
