import sys
import tomllib
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import reach

ROOT = Path(__file__).resolve().parents[2]

LOCK = """---
lockfileVersion: '9.0'

importers:

  .:
    packageManagerDependencies:
      pnpm:
        specifier: 12.14.0
        version: 12.14.0

---
lockfileVersion: '9.0'

settings:
  autoInstallPeers: true

catalogs:
  default:
    zod:
      specifier: ^4
      version: 4.0.0

overrides:
  'ws@<8': ^8

importers:

  .: {}

  apps/one:
    dependencies:
      '@kbve/lib':
        specifier: workspace:*
        version: link:../../packages/lib
    devDependencies:
      vite:
        specifier: ^8
        version: 8.0.0(esbuild@1.0.0)

  apps/two:
    dependencies:
      old-zod:
        specifier: npm:zod@^3
        version: zod@3.0.0

  packages/lib:
    dependencies:
      zod:
        specifier: 'catalog:'
        version: 4.0.0
    devDependencies:
      jsdom:
        specifier: ^30
        version: 30.0.0

packages:

  esbuild@1.0.0:
    resolution: {integrity: sha512-esbuild}
    engines: {node: '>=18'}

  jsdom@30.0.0:
    resolution: {integrity: sha512-jsdom}

  vite@8.0.0:
    resolution: {integrity: sha512-vite}
    peerDependencies:
      esbuild: '*'

  zod@3.0.0:
    resolution: {integrity: sha512-zod3}

  zod@4.0.0:
    resolution: {integrity: sha512-zod4}

snapshots:

  esbuild@1.0.0: {}

  jsdom@30.0.0: {}

  vite@8.0.0(esbuild@1.0.0):
    dependencies:
      esbuild: 1.0.0
    transitivePeerDependencies:
      - terser

  zod@3.0.0: {}

  zod@4.0.0: {}
"""


class PnpmLock(unittest.TestCase):
    def reached(self, *swaps):
        new = LOCK
        for old, text in swaps:
            self.assertIn(old, new)
            new = new.replace(old, text)
        return reach.pnpm_lock(LOCK, new)

    def test_a_package_reaches_the_projects_that_install_it(self):
        self.assertEqual(self.reached(("sha512-zod3", "sha512-x")), {"apps/two"})

    def test_a_package_under_a_package_does_too(self):
        self.assertEqual(
            self.reached(("esbuild@1.0.0", "esbuild@1.0.1"), ("esbuild: 1.0.0", "esbuild: 1.0.1")),
            {"apps/one"},
        )

    def test_a_workspace_package_passes_on_what_it_runs_with_only(self):
        self.assertEqual(
            self.reached(("sha512-zod4", "sha512-x")), {"apps/one", "packages/lib"}
        )
        self.assertEqual(self.reached(("sha512-jsdom", "sha512-x")), {"packages/lib"})

    def test_text_that_installs_nothing_else_reaches_none(self):
        self.assertEqual(
            self.reached(("specifier: ^30", "specifier: ^30.0"), (">=18", ">=20")), set()
        )

    def test_what_cannot_be_placed_reaches_all(self):
        for swap in (
            ("autoInstallPeers: true", "autoInstallPeers: false"),
            ("version: 12.14.0", "version: 12.15.0"),
            ("  .: {}", "  .:\n    dependencies:\n      zod:\n        specifier: ^4\n        version: 4.0.0"),
        ):
            with self.subTest(swap=swap[1]):
                self.assertIs(self.reached(swap), reach.ALL)

    def test_what_is_not_understood_raises(self):
        for swap in (
            ("version: zod@3.0.0", "version: zod@3.9.9"),
            ("  zod@3.0.0: {}", "  ? zod@3.0.0\n  : {}"),
        ):
            with self.subTest(swap=swap[1]), self.assertRaises(ValueError):
                self.reached(swap)

    def test_the_lockfile_of_this_tree_is_understood(self):
        text = (ROOT / reach.PNPM_LOCK).read_text()
        self.assertEqual(reach.pnpm_lock(text, text), set())


class PnpmWorkspace(unittest.TestCase):
    OLD = "catalog:\n    zod: ^4 # why\noverrides:\n    ws: ^8\nauditConfig:\n    x: 1\n"

    def test_the_lockfile_answers_for_the_catalog_and_overrides(self):
        new = self.OLD.replace("^8", "^9").replace("^4", "^5")
        self.assertEqual(reach.pnpm_workspace(self.OLD, new, True), set())
        self.assertIs(reach.pnpm_workspace(self.OLD, new, False), reach.ALL)

    def test_the_settings_of_this_tree_are_understood(self):
        text = (ROOT / reach.PNPM_WORKSPACE).read_text()
        self.assertEqual(reach.pnpm_workspace(text, text + "# x\n", False), set())
        pins = (ROOT / ".prototools").read_text()
        self.assertEqual(reach.tools(pins, pins), set())

    def test_a_comment_or_an_audit_exception_reaches_none(self):
        new = "# x\n" + self.OLD.replace("why", "because").replace("x: 1", "x: 2")
        self.assertEqual(reach.pnpm_workspace(self.OLD, new, False), set())

    def test_any_other_setting_reaches_all(self):
        new = self.OLD + "allowBuilds:\n    esbuild: true\n"
        self.assertIs(reach.pnpm_workspace(self.OLD, new, True), reach.ALL)


def package(name, version="1.0.0", deps=(), registry=True, checksum="a"):
    source = f'source = "registry"\nchecksum = "{checksum}"\n' if registry else ""
    needs = ", ".join(f'"{d}"' for d in deps)
    return (
        f'[[package]]\nname = "{name}"\nversion = "{version}"\n{source}'
        f"dependencies = [{needs}]\n"
    )


def cargo_lock(serde="a", app="1.0.0", syn=("1.0.0",), extra=""):
    return "".join(
        [
            package("app", app, ["lib"], registry=False),
            package("lib", "1.0.0", ["serde"], registry=False),
            package("tool", "1.0.0", ["syn" if len(syn) == 1 else "syn 1.0.0"], registry=False),
            package("serde", checksum=serde),
            *(package("syn", v) for v in syn),
            extra,
        ]
    )


class CargoLock(unittest.TestCase):
    def reached(self, seeds=(), **new):
        return reach.cargo_lock(cargo_lock(), cargo_lock(**new), seeds)

    def test_a_crate_reaches_the_members_that_build_it(self):
        self.assertEqual(self.reached(serde="b"), {"app", "lib"})

    def test_a_members_own_release_reaches_none(self):
        self.assertEqual(self.reached(app="1.1.0"), set())

    def test_a_second_version_of_a_crate_does_not_reach_users_of_the_first(self):
        self.assertEqual(self.reached(syn=("1.0.0", "2.0.0")), set())

    def test_a_new_member_is_reached(self):
        self.assertEqual(self.reached(extra=package("new", registry=False)), {"new"})

    def test_a_seed_reaches_what_builds_from_it(self):
        self.assertEqual(self.reached(seeds={"lib"}), {"app", "lib"})

    def test_a_git_crate_is_named_without_its_revision_and_a_new_one_reaches_its_users(self):
        def lock(rev):
            source = "git+https://example.test/egui?branch=base"
            return package(
                "app", deps=[f"emath 1.0.0 ({source})"], registry=False
            ) + (
                f'[[package]]\nname = "emath"\nversion = "1.0.0"\n'
                f'source = "{source}#{rev}"\ndependencies = []\n'
            )

        self.assertEqual(reach.cargo_lock(lock("a" * 40), lock("a" * 40)), set())
        self.assertEqual(reach.cargo_lock(lock("a" * 40), lock("b" * 40)), {"app"})

    def test_the_lockfile_of_this_tree_is_understood(self):
        text = (ROOT / "Cargo.lock").read_text()
        self.assertEqual(reach.cargo_lock(text, text), set())


class CargoRoot(unittest.TestCase):
    OLD = '[workspace]\nmembers = ["a"]\n[workspace.dependencies]\nserde = "1"\n'

    def test_a_dependency_line_names_itself(self):
        new = self.OLD.replace('"1"', '"2"')
        self.assertEqual(reach.cargo_root(self.OLD, new), {"serde"})
        self.assertEqual(reach.cargo_root(self.OLD, "# x\n" + self.OLD), set())

    def test_a_profile_reaches_all(self):
        new = self.OLD + "[profile.dev]\ndebug = 0\n"
        self.assertIs(reach.cargo_root(self.OLD, new), reach.ALL)

    def test_a_change_of_members_reaches_all(self):
        new = self.OLD.replace('["a"]', '["a", "b"]')
        self.assertIs(reach.cargo_root(self.OLD, new), reach.ALL)

    def test_a_member_more_reaches_nothing_of_one_named_crate(self):
        grown = self.OLD.replace('["a"]', '["a", "b"]')
        self.assertEqual(reach.cargo_root(self.OLD, grown, grown=True), set())
        self.assertEqual(reach.cargo_root(self.OLD, grown.replace('"1"', '"2"'), grown=True), {"serde"})
        self.assertIs(reach.cargo_root(grown, self.OLD, grown=True), reach.ALL)
        profile = grown + "[profile.dev]\ndebug = 0\n"
        self.assertIs(reach.cargo_root(self.OLD, profile, grown=True), reach.ALL)

    def test_a_manifest_that_is_not_understood_raises(self):
        listed = '[workspace]\nmembers = ["a"]\ndependencies = []\n'
        for new in ("[workspace", "workspace = 1\n", "workspace = []\n", listed):
            with self.subTest(new=new), self.assertRaises(
                (AttributeError, TypeError, tomllib.TOMLDecodeError)
            ):
                reach.cargo_root(self.OLD, new)

    def test_a_crate_that_takes_the_line_inherits_it(self):
        for text, does in (
            ("[dependencies]\nserde.workspace = true", True),
            ("[target.'cfg(unix)'.dev-dependencies]\nserde = {workspace = true}", True),
            ('[dependencies]\nserde = "1"', False),
            ("[dependencies]\ntokio.workspace = true", False),
        ):
            with self.subTest(text=text):
                self.assertEqual(reach.inherits(tomllib.loads(text), {"serde"}), does)


if __name__ == "__main__":
    unittest.main()
