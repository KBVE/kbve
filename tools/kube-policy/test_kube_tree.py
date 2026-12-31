"""A checkout without the kube tree skips the checks that read it; a tree named on purpose must exist."""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SH = shutil.which("sh")
ALERTS = ("rabbitmq", "vibeshine", "longhorn")


def py(name, *args):
    return (sys.executable, f"tools/kube-policy/{name}.py", *args)


def sh(name, *args):
    return (SH, f"tools/kube-policy/{name}.sh", *args)


class KubeTree(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.root = Path(cls.tmp.name)
        (cls.root / "tools/kube-policy").mkdir(parents=True)
        for f in HERE.iterdir():
            if f.is_file() and f.suffix in (".py", ".sh", ".txt") and not f.name.startswith("test_"):
                shutil.copy(f, cls.root / "tools/kube-policy")

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_in(self, cmd, **env):
        """cmd in a checkout that holds these scripts and no kube tree, KUBE_POLICY_* unset unless env sets it."""
        base = {k: v for k, v in os.environ.items() if not k.startswith("KUBE_POLICY_")}
        return subprocess.run(cmd, cwd=self.root, env={**base, **env}, capture_output=True, text=True, timeout=120)

    def test_a_checkout_without_the_tree_skips_and_passes(self):
        for cmd in [py(n) for n in ("shared_ip", "gateway_log", "pg_extensions", "lfs_gc")] + [py("render", "out")]:
            with self.subTest(cmd[1]):
                r = self.run_in(cmd)
                self.assertEqual((r.returncode, r.stdout.startswith("SKIP "), r.stderr), (0, True, ""))

    @unittest.skipUnless(SH, "sh")
    def test_the_shell_checks_skip_and_pass(self):
        for cmd in [sh("check")] + [sh(f"{n}-alerts-test") for n in ALERTS]:
            with self.subTest(cmd[1]):
                r = self.run_in(cmd)
                self.assertEqual((r.returncode, r.stdout.startswith("SKIP "), r.stderr), (0, True, ""))

    def test_the_cloudflare_check_skips_the_manifests_and_goes_on_to_the_code(self):
        # Its status is the copies' to give, and this checkout holds none.
        self.assertTrue(self.run_in(py("cloudflare_ranges")).stdout.startswith("SKIP "))

    def test_a_tree_named_on_purpose_that_is_missing_is_an_error(self):
        cmds = [py(n) for n in ("shared_ip", "gateway_log", "pg_extensions", "lfs_gc", "cloudflare_ranges")]
        cmds += [py("render", "out")]
        if SH:
            cmds += [sh("check"), sh("rabbitmq-alerts-test")]
        for cmd in cmds:
            with self.subTest(cmd[1]):
                r = self.run_in(cmd, KUBE_POLICY_DIR="nowhere")
                self.assertEqual(r.returncode, 1, r.stdout)
                self.assertIn("nowhere does not exist", r.stderr)
                self.assertNotIn("SKIP", r.stdout)

    def test_a_directory_given_as_an_argument_must_exist(self):
        for name in ("shared_ip", "gateway_log", "pg_extensions"):
            with self.subTest(name):
                r = self.run_in(py(name, "nowhere"))
                self.assertEqual(r.returncode, 1, r.stdout)
                self.assertIn("nowhere does not exist", r.stderr)
                self.assertNotIn("SKIP", r.stdout)

    def test_a_tree_outside_the_repository_is_refused(self):
        for name in (str(self.root), "../elsewhere", "a/../../b"):
            with self.subTest(name):
                r = self.run_in(py("shared_ip"), KUBE_POLICY_DIR=name)
                self.assertEqual(r.returncode, 1)
                self.assertIn("inside the repository", r.stderr)

    def test_the_variable_moves_the_tree_every_check_reads(self):
        (self.root / "other").mkdir(exist_ok=True)
        r = self.run_in(py("shared_ip"), KUBE_POLICY_DIR="other")
        self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))
        r = self.run_in(py("pg_extensions"), KUBE_POLICY_DIR="other")
        self.assertEqual(r.returncode, 1)
        self.assertIn("other: no cluster with supautils found", r.stderr)
        r = self.run_in(py("render", "out"), KUBE_POLICY_DIR="other")
        self.assertEqual((r.returncode, r.stdout), (0, "0/0 apps rendered\n"))

    @unittest.skipUnless(SH, "sh")
    def test_a_tree_without_the_manifest_is_an_error_not_a_skip(self):
        (self.root / "other").mkdir(exist_ok=True)
        r = self.run_in(sh("rabbitmq-alerts-test"), KUBE_POLICY_DIR="other")
        self.assertEqual(r.returncode, 1)
        self.assertIn("other/rabbitmq/manifests/rabbitmq-monitoring.yaml does not exist", r.stderr)
        self.assertNotIn("SKIP", r.stdout)

    @unittest.skipUnless(SH, "sh")
    def test_check_all_fails_when_no_app_renders(self):
        (self.root / "other").mkdir(exist_ok=True)
        r = self.run_in(sh("check", "--all"), KUBE_POLICY_DIR="other")
        self.assertEqual(r.returncode, 1)
        self.assertIn("no app rendered", r.stderr)


if __name__ == "__main__":
    unittest.main()
