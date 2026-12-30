from __future__ import annotations

from kbve_graph.ask import edges, owner, reach, resolve, reverse, where

MOON = [
    {"id": "web", "source": "apps/web", "dependencies": [{"id": "ui"}]},
    {"id": "web-e2e", "source": "apps/web/e2e", "dependencies": [{"id": "web"}]},
    {"id": "ui", "source": "packages/ui", "dependencies": [{"id": "core"}]},
    {"id": "core", "source": "crates/core"},
]


def test_a_path_belongs_to_the_deepest_project():
    assert owner("apps/web/e2e/login.spec.ts", MOON)["id"] == "web-e2e"
    assert owner("./apps/web/src/main.ts", MOON)["id"] == "web"
    assert owner("tools/nowhere", MOON) is None


def test_a_target_resolves_by_id_root_or_path():
    assert resolve("UI", MOON)["id"] == "ui"
    assert resolve("crates/core/", MOON)["id"] == "core"
    assert resolve("packages/ui/src/button.tsx", MOON)["id"] == "ui"


def test_dependents_reach_through_the_chain_with_hop_counts():
    assert reach("core", reverse(edges(MOON))) == {"ui": 1, "web": 2, "web-e2e": 3}
    assert reach("web", edges(MOON)) == {"ui": 1, "core": 2}
    assert reach("web-e2e", reverse(edges(MOON))) == {}


DIRS = [
    {
        "files": [{"path": "crates/core/src/lib.rs"}, {"path": "crates/core/src/build.rs"}],
        "symbols": [
            {"f": 1, "label": "rebuild_all()", "loc": "L9"},
            {"f": 0, "label": "build()", "loc": "L40"},
            {"f": 0, "label": "lib.rs", "loc": "L1"},
        ],
    }
]


def test_where_puts_exact_names_before_substrings():
    assert where("build", DIRS, 10) == [
        ("crates/core/src/lib.rs", "40", "build()"),
        ("crates/core/src/build.rs", "9", "rebuild_all()"),
    ]
    assert where("build()", DIRS, 1) == [("crates/core/src/lib.rs", "40", "build()")]
    assert where("missing", DIRS, 10) == []
