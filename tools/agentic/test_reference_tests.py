import contextlib
import io
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import reference_tests as reference


class DataOnly(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=reference.PUBLIC)
        self.addCleanup(tmp.cleanup)
        top = Path(tmp.name).resolve()
        self.public, self.external = top / "public", top / "reference"
        self.public.mkdir()
        self.external.mkdir()

    def write(self, root, path, text):
        file = root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        return file

    def path_type(self, files=()):
        return reference.data_path(
            self.public, self.external, files, {"apps/demo"},
        )

    def test_public_data_wins_and_only_missing_product_data_is_read(self):
        self.write(self.public, "apps/demo/a.ts", "public")
        self.write(self.external, "apps/demo/a.ts", "other")
        self.write(self.external, "apps/demo/b.ts", "synthetic")
        self.write(self.external, "tools/agentic/triage.toml", "not trusted")
        root = self.path_type()(self.public)
        self.assertEqual((root / "apps/demo/a.ts").read_text(), "public")
        self.assertEqual((root / "apps/demo/b.ts").read_text(), "synthetic")
        self.assertFalse((root / "tools/agentic/triage.toml").exists())

    def test_model_fixture_is_text_and_import_cannot_escape(self):
        import needs

        self.write(self.external, "apps/demo/src/a.test.ts",
                   "import './rig.fixture'; throw new Error('never execute')")
        self.write(self.external, "apps/demo/src/rig.fixture.ts",
                   "read('../public/models/wolf.glb')")
        root = self.path_type(["apps/demo/src/a.test.ts"])(self.public)
        self.assertEqual(
            needs.read_by_tests(root, "apps/demo"),
            ["apps/demo/public/models/wolf.glb"],
        )
        self.write(self.external, "apps/demo/src/a.test.ts",
                   "import '../../../../outside.fixture'")
        with self.assertRaises(ValueError):
            needs.read_by_tests(root, "apps/demo")

    def test_reference_symlink_escape_is_rejected(self):
        target = self.write(self.public, "outside.ts", "synthetic")
        link = self.external / "apps/demo/a.ts"
        link.parent.mkdir(parents=True)
        try:
            link.symlink_to(target)
        except OSError:
            self.skipTest("symlinks unavailable")
        with self.assertRaises(ValueError):
            (self.path_type()(self.public) / "apps/demo/a.ts").read_text()

    def test_index_reader_disables_locks_and_fsmonitor_and_captures_output(self):
        with mock.patch.object(reference.shutil, "which", return_value="host-git"), \
                mock.patch.object(reference.subprocess, "run") as run:
            run.return_value.stdout = b"apps/demo/a.ts\0"
            self.assertEqual(reference.local_files(self.external), ["apps/demo/a.ts"])
        args, kwargs = run.call_args
        self.assertIn("core.fsmonitor=false", args[0])
        self.assertEqual(kwargs["env"]["GIT_OPTIONAL_LOCKS"], "0")
        self.assertTrue(kwargs["capture_output"])

    def test_existing_public_configuration_is_kept_and_patches_restore(self):
        import needs
        import test_needs as n
        import test_package_inputs as p
        import test_triage as t
        import triage

        original = (n.ROOT, p.ROOT, t.ROOT, triage.TABLE, dict(needs.NEEDS))
        self.write(self.public, "tools/agentic/moon.yml",
                   "tasks:\n    test:\n        inputs: ['**/*']\n")
        with mock.patch.object(reference, "PUBLIC", self.public), \
                mock.patch.object(reference, "local_files", side_effect=[
            ["apps/chuckrpg/game/src/a.test.ts"], ["apps/rareicon/game/src/a.rs"],
        ]):
            with reference.reference_data(self.external):
                self.assertEqual(triage.TABLE, original[3])
                self.assertEqual(needs.NEEDS, original[4])
                self.assertEqual(t.agentic_test_inputs(), n.agentic_test_inputs())
                self.assertEqual(p.tracked("apps/rareicon/*"),
                                 ["apps/rareicon/game/src/a.rs"])
                self.assertEqual(p.tracked("apps/chuckrpg/*"),
                                 ["apps/chuckrpg/game/src/a.test.ts"])
        self.assertEqual((n.ROOT, p.ROOT, t.ROOT), original[:3])

    @mock.patch.object(reference.sys, "platform", "linux")
    def test_external_failures_print_only_counts_and_baseline_must_pass(self):
        class Failure(unittest.TestCase):
            def runTest(self):
                print("synthetic-private-value")
                with self.subTest(path="synthetic-private-path"):
                    self.fail("synthetic-private-value")

        out = io.StringIO()
        with mock.patch.object(unittest.defaultTestLoader, "loadTestsFromNames",
                               return_value=unittest.TestSuite([Failure()])), \
                mock.patch.object(reference, "reference_data") as data, \
                contextlib.redirect_stdout(out):
            self.assertEqual(reference.main(["--reference-root", str(self.external)]), 1)
        data.assert_not_called()
        self.assertNotIn("synthetic-private", out.getvalue())
        self.assertIn("public: tests=1 failures=1", out.getvalue())

    @mock.patch.object(reference.sys, "platform", "linux")
    def test_invalid_reference_errors_are_generic(self):
        out = io.StringIO()
        with mock.patch.object(reference, "run_checks", return_value=True), \
                contextlib.redirect_stdout(out):
            self.assertEqual(reference.main(["--reference-root", "synthetic-private-path"]), 2)
        self.assertNotIn("synthetic-private", out.getvalue())

    @mock.patch.object(reference.sys, "platform", "linux")
    def test_supplementary_errors_do_not_emit_source_or_tracebacks(self):
        class Error(unittest.TestCase):
            def runTest(self):
                print("synthetic-private-value")
                raise OSError("synthetic-private-path")

        suites = [unittest.TestSuite(), unittest.TestSuite([Error()])]
        out = io.StringIO()
        with mock.patch.object(unittest.defaultTestLoader, "loadTestsFromNames",
                               side_effect=suites), \
                mock.patch.object(reference, "reference_data",
                                  return_value=contextlib.nullcontext()), \
                contextlib.redirect_stdout(out):
            self.assertEqual(reference.main(["--reference-root", str(self.external)]), 1)
        self.assertNotIn("synthetic-private", out.getvalue())
        self.assertNotIn("Traceback", out.getvalue())
        self.assertIn("reference: tests=1 failures=0 errors=1", out.getvalue())

    def test_windows_requires_utf8_before_loading_tests_or_reference_data(self):
        for enabled, expected in ((0, 2), (1, 0)):
            with self.subTest(utf8=enabled):
                out = io.StringIO()
                with mock.patch.object(reference.sys, "platform", "win32"), \
                        mock.patch.object(reference.sys, "flags",
                                          mock.Mock(utf8_mode=enabled)), \
                        mock.patch.object(reference, "run_checks", return_value=True) as checks, \
                        mock.patch.object(reference, "reference_data",
                                          return_value=contextlib.nullcontext()) as data, \
                        contextlib.redirect_stdout(out):
                    self.assertEqual(reference.main([
                        "--reference-root", "synthetic-private-path",
                    ]), expected)
                self.assertNotIn("synthetic-private", out.getvalue())
                if enabled:
                    self.assertEqual(checks.call_count, 2)
                    data.assert_called_once()
                else:
                    checks.assert_not_called()
                    data.assert_not_called()
                    self.assertIn("python -I -B -X utf8", out.getvalue())

    def test_missing_game_uses_text_discovery_and_reference_project_glob(self):
        import needs
        import test_triage as t

        self.write(self.public, ".moon/workspace.yml", "projects:\n")
        self.write(self.external, ".moon/workspace.yml",
                   "projects:\n    globs:\n        - 'apps/*'\n")
        self.write(self.external, "apps/rareicon/moon.yml",
                   "tasks:\n    check:\n        command: 'must not run'\n")
        game = "apps/chuckrpg/game"
        suite = f"{game}/src/a.test.ts"
        self.write(self.external, suite, "read('../public/models/wolf.glb')")
        original = dict(needs.NEEDS)
        with mock.patch.object(reference, "PUBLIC", self.public), \
                mock.patch.object(reference, "local_files", side_effect=[
                    [], [suite, "apps/rareicon/game/src/a.rs"],
                ]):
            with reference.reference_data(self.external):
                self.assertEqual(needs.NEEDS["chuckrpg-game:test"],
                                 [f"{game}/public/models/wolf.glb"])
                self.assertEqual(
                    t.project_dir("rareicon").relative_to(self.public).as_posix(),
                    "apps/rareicon",
                )
                self.assertEqual(
                    t.manifests.tracked("apps\\rareicon\\game/*"),
                    ["apps/rareicon/game/src/a.rs"],
                )
        self.assertEqual(needs.NEEDS, original)
