"""Offline checks that watch.toml's pins still match the files they read."""

import contextlib
import io
import json
import os
import re
import subprocess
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


# Invented pins: one in kube/, one outside it, one that asks the cluster.
SYNTHETIC_PINS = """
[[pin]]
name = "manifest-pin"
file = "kube/thing/values.txt"
match = 'thing:([0-9.]+)'
github = "example/thing"

[[pin]]
name = "outside-pin"
file = "docker/Dockerfile"
match = 'ARG V=([0-9.]+)'
github = "example/outside"

[[pin]]
name = "live-pin"
live = "kubelet"
requires = "kube"
file = ".tools"
match = 'kubectl=([0-9.]+)'
github = "example/live"
"""


def synthetic_tree(root, chart, number):
    files = {
        # JSON is YAML, and can be parsed without PyYAML.
        "kube/app/application.yaml": json.dumps(
            {
                "kind": "Application",
                "spec": {
                    "source": {
                        "chart": chart,
                        "repoURL": "https://charts.example.invalid",
                        "targetRevision": number,
                    }
                },
            }
        ),
        "kube/thing/values.txt": f"thing:{number}",
        "docker/Dockerfile": f"ARG V={number}",
        ".tools": f"kubectl={number}",
    }
    for name, text in files.items():
        path = Path(root, name)
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


class SourceRoot(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.temp = Path(temp.name)
        self.checkout = self.temp / "checkout"
        # Brackets: a root is a path, not a glob pattern.
        self.other = self.temp / "other[1]"
        synthetic_tree(self.checkout, "default-chart", "1.0.0")
        synthetic_tree(self.other, "other-chart", "2.0.0")
        # Only the checkout has the file outside kube/.
        (self.other / "docker/Dockerfile").unlink()
        (self.other / "docker").rmdir()
        (self.temp / "watch.toml").write_text(SYNTHETIC_PINS)

        self.commands = []
        for patcher in (
            mock.patch.object(watch, "HERE", str(self.temp)),
            mock.patch.object(watch, "SKIPPED", []),
            mock.patch.object(watch, "ASSUMED", set()),
            mock.patch.object(
                watch.yaml,
                "safe_load_all",
                create=True,
                side_effect=lambda s: [json.loads(s)],
            ),
            mock.patch.object(watch, "helm_versions", return_value=[(3, 0, 0)]),
            mock.patch.object(watch, "github_versions", return_value=[(3, 0, 0)]),
            mock.patch("urllib.request.urlopen", side_effect=AssertionError),
            mock.patch("subprocess.run", side_effect=self.command),
            mock.patch.dict(os.environ, {}, clear=True),
        ):
            patcher.start()
            self.addCleanup(patcher.stop)
        for cached in (watch.github_token, watch.node_info):
            cached.cache_clear()
            self.addCleanup(cached.cache_clear)

    def command(self, args, **kwargs):
        self.commands.append(args[0])
        if args[0] == "git":
            return subprocess.CompletedProcess(args, 0, f"{self.checkout}\n")
        # No gh and no cluster.
        raise FileNotFoundError(args[0])

    def run_main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with (
            mock.patch.object(sys, "argv", ["watch.py", *args]),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(err),
        ):
            watch.main()
        return out.getvalue(), err.getvalue()

    def currents(self, out):
        return {r["name"]: r["current"] for r in json.loads(out)}

    def expected(self, chart, number):
        names = (chart, "manifest-pin", "outside-pin", "live-pin")
        return dict.fromkeys(names, number)

    def test_the_default_still_reads_the_checkout(self):
        out, _ = self.run_main("--json")
        self.assertEqual(self.currents(out), self.expected("default-chart", "1.0.0"))
        self.assertIn("git", self.commands)

    def test_a_source_root_supplies_only_what_depends_on_kube(self):
        out, err = self.run_main("--json", "--source-root", str(self.other))
        self.assertEqual(
            self.currents(out),
            {**self.expected("other-chart", "2.0.0"), "outside-pin": "1.0.0"},
        )
        self.assertEqual(err, "")
        rows = json.loads(out)
        for row in rows:
            self.assertEqual(
                list(row),
                ["name", "current", "latest", "behind", "patch", "assumed"],
            )
        self.assertEqual([r["name"] for r in rows if r["assumed"]], ["live-pin"])

    def assert_refused(self, root, message):
        err = io.StringIO()
        with (
            mock.patch.object(sys, "argv", ["watch.py", "--source-root", root]),
            contextlib.redirect_stderr(err),
            self.assertRaises(SystemExit) as exit_,
        ):
            watch.main()
        self.assertEqual(exit_.exception.code, 2)
        self.assertIn(message, err.getvalue())
        self.assertEqual(self.commands, [])
        self.assert_nothing_queried()

    def assert_nothing_queried(self):
        watch.helm_versions.assert_not_called()
        watch.github_versions.assert_not_called()

    def test_a_bad_source_root_is_refused_before_anything_is_asked(self):
        self.assert_refused("", "does not exist")
        self.assert_refused(str(self.temp / "absent"), "does not exist")
        self.assert_refused(str(self.temp / "watch.toml"), "is not a directory")

    def test_a_missing_kube_side_file_does_not_fall_back(self):
        for name in ("kube/thing/values.txt", ".tools"):
            with self.subTest(name):
                text = (self.other / name).read_text()
                (self.other / name).unlink()
                self.assert_refused(str(self.other), f"missing: {name}")
                (self.other / name).write_text(text)
        empty = self.temp / "empty"
        empty.mkdir()
        self.assert_refused(str(empty), "missing: kube/, .tools")

    def test_require_complete_refuses_a_skipped_pin_before_any_query(self):
        for name in ("kube/app/application.yaml", "kube/thing/values.txt"):
            (self.checkout / name).unlink()
        for name in ("kube/app", "kube/thing", "kube"):
            (self.checkout / name).rmdir()
        with self.assertRaises(SystemExit) as exit_:
            self.run_main("--json", "--require-complete")
        self.assertEqual(
            exit_.exception.code,
            "watch.py: --require-complete: 2 configured pins cannot be read; "
            "nothing was queried",
        )
        self.assertEqual(self.commands, ["git"])
        self.assert_nothing_queried()
        # Without the flag the same tree still answers, with what it has.
        out, _ = self.run_main("--json")
        self.assertEqual(self.currents(out), {"outside-pin": "1.0.0"})

    def test_require_complete_does_not_change_a_complete_answer(self):
        self.assertEqual(
            self.run_main("--json", "--require-complete"), self.run_main("--json")
        )

    def test_a_missing_checkout_file_is_not_taken_from_the_source_root(self):
        synthetic_tree(self.other, "other-chart", "2.0.0")
        (self.checkout / "docker/Dockerfile").unlink()
        (self.checkout / "docker").rmdir()
        with self.assertRaises(SystemExit) as exit_:
            self.run_main("--source-root", str(self.other))
        self.assertIn("checkout is missing: docker/Dockerfile", exit_.exception.code)
        self.assertEqual(self.commands, ["git"])
        self.assert_nothing_queried()


if __name__ == "__main__":
    unittest.main()
