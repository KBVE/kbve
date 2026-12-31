"""Offline checks that watch.toml's pins still match the files they read."""

import os
import re
import sys
import tempfile
import tomllib
import types
import unittest
from pathlib import Path
from unittest import mock

# CI's python has no PyYAML, and nothing tested here parses YAML.
sys.modules.setdefault("yaml", types.ModuleType("yaml"))

import watch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
PINS = tomllib.loads((HERE / "watch.toml").read_text())["pin"]
# The trees whose pins are skipped because they have not moved into this
# repository yet. Anything else that goes missing is a broken pin.
PENDING = {"kube"}


class Pins(unittest.TestCase):
    def test_every_pin_finds_a_version(self):
        for p in PINS:
            with self.subTest(p["name"]):
                if watch.dormant(ROOT, p):
                    continue
                m = re.search(p["match"], (ROOT / p["file"]).read_text())
                self.assertIsNotNone(m)
                self.assertRegex(m.group(1), r"^\d+\.\d+\.\d+")

    def test_only_a_tree_still_to_move_makes_a_pin_dormant(self):
        for p in PINS:
            with self.subTest(p["name"]):
                if watch.dormant(ROOT, p):
                    self.assertIn(watch.tree(p), PENDING)

    def test_names_are_unique(self):
        names = [p["name"] for p in PINS]
        self.assertEqual(len(names), len(set(names)))

    def test_both_ends_of_buildkit_are_watched(self):
        files = {p["file"] for p in PINS if p["github"] == "moby/buildkit"}
        self.assertEqual(
            files,
            {"kube/buildkit/manifests/buildkitd.yaml", "docker/runner/Dockerfile"},
        )


class Dormancy(unittest.TestCase):
    def test_a_pin_waits_for_its_tree(self):
        manifest = {"file": "kube/argocd/manifests/kustomization.yaml"}
        client = {"file": ".prototools", "requires": "kube"}
        with tempfile.TemporaryDirectory() as root:
            (Path(root) / ".prototools").write_text("")
            self.assertTrue(watch.dormant(root, manifest))
            self.assertTrue(watch.dormant(root, client))
            (Path(root) / "kube").mkdir()
            self.assertFalse(watch.dormant(root, manifest))
            self.assertFalse(watch.dormant(root, client))


class Versions(unittest.TestCase):
    def test_a_component_tag_is_not_the_projects_version(self):
        self.assertEqual(
            watch.own_versions(["dockerfile/1.29.0", "v0.35.2", "v0.36.0-rc1"]),
            [(0, 35, 2)],
        )


class Token(unittest.TestCase):
    def setUp(self):
        watch.github_token.cache_clear()
        self.addCleanup(watch.github_token.cache_clear)

    def test_no_token_is_not_an_error(self):
        with (
            mock.patch.dict(os.environ, {}, clear=True),
            mock.patch("subprocess.run", side_effect=FileNotFoundError),
        ):
            self.assertIsNone(watch.github_token())

    def test_the_environment_is_enough_and_gh_is_not_started(self):
        with (
            mock.patch.dict(os.environ, {"GITHUB_TOKEN": "from-env"}, clear=True),
            mock.patch("subprocess.run") as run,
        ):
            self.assertEqual(watch.github_token(), "from-env")
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
