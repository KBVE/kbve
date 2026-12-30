from __future__ import annotations

from kbve_graph.projects import doc_index, project_graph, with_manifest_edges

MOON = [
    {"id": "kbve-web", "source": "apps/kbve/web", "layer": "application", "language": "typescript"},
    {
        "id": "jedi",
        "source": "crates/jedi",
        "layer": "library",
        "dependencies": [{"id": "holy", "scope": "production"}],
    },
    {"id": "holy", "source": "crates/holy", "layer": "library"},
    {"id": "bevy_tasker", "source": "crates/bevy_tasker", "layer": "library"},
]


def test_nodes_carry_the_moon_layer_and_root():
    g = project_graph(MOON)["graph"]
    assert g["nodes"]["kbve-web"]["type"] == "application"
    assert g["nodes"]["jedi"]["data"]["root"] == "crates/jedi"
    assert g["dependencies"]["jedi"] == [{"source": "jedi", "target": "holy", "type": "production"}]
    assert list(g["nodes"]) == sorted(g["nodes"])


def _doc(root, name, frontmatter):
    (root / "project").mkdir(parents=True, exist_ok=True)
    (root / "project" / f"{name}.mdx").write_text(f"---\n{frontmatter}\n---\n\nbody\nkey: ignored\n")


def test_doc_index_matches_path_then_id_then_dirname(tmp_path):
    _doc(tmp_path, "kbve-web", "source_path: apps/kbve/web")
    _doc(tmp_path, "jedi-crate", "source_path: packages/rust/jedi\nkey: jedi")
    _doc(tmp_path, "holy", "title: Holy")
    assert doc_index(tmp_path, MOON) == {
        "apps/kbve/web": "project/kbve-web",
        "crates/holy": "project/holy",
        "crates/jedi": "project/jedi-crate",
    }


def test_doc_index_reads_only_frontmatter(tmp_path):
    _doc(tmp_path, "unrelated", "title: Unrelated")
    assert doc_index(tmp_path, [{"id": "ignored", "source": "crates/ignored"}]) == {}


def test_a_nested_project_takes_its_parents_page(tmp_path):
    _doc(tmp_path, "mail", "source_path: services/mail")
    moon = [{"id": "mail", "source": "services/mail"}, {"id": "mail-e2e", "source": "services/mail/e2e"}]
    assert doc_index(tmp_path, moon) == {"services/mail": "project/mail", "services/mail/e2e": "project/mail"}


def test_nested_manifests_add_the_edges_moon_misses(tmp_path):
    (tmp_path / "Cargo.toml").write_text('[workspace.dependencies]\nholy = { path = "crates/holy" }\n')
    game = tmp_path / "apps" / "game" / "client"
    game.mkdir(parents=True)
    (game / "Cargo.toml").write_text(
        '[dependencies]\njedi = { path = "../../../crates/jedi" }\nholy = { workspace = true }\nserde = "1"\n'
        '[dev-dependencies]\njedi = { path = "../../../crates/jedi" }\n'
    )
    (game / "package.json").write_text('{"devDependencies": {"@kbve/ui": "workspace:*", "react": "19"}}')
    ui = tmp_path / "packages" / "ui"
    ui.mkdir(parents=True)
    (ui / "package.json").write_text('{"name": "@kbve/ui"}')
    moon = [
        {"id": "game", "source": "apps/game", "dependencies": [{"id": "holy", "scope": "production"}]},
        {"id": "jedi", "source": "crates/jedi"},
        {"id": "holy", "source": "crates/holy"},
        {"id": "ui", "source": "packages/ui"},
    ]
    deps = with_manifest_edges(tmp_path, moon)[0]["dependencies"]
    assert deps == [
        {"id": "holy", "scope": "production"},
        {"id": "jedi", "scope": "production", "source": "manifest"},
        {"id": "ui", "scope": "development", "source": "manifest"},
    ]
