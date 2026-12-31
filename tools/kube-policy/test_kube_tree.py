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
            if f.is_file() and f.suffix in (".py", ".sh", ".txt", ".yaml") and not f.name.startswith("test_"):
                shutil.copy(f, cls.root / "tools/kube-policy")

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def run_in(self, cmd, **env):
        """cmd in a checkout that holds these scripts and no kube tree, KUBE_POLICY_* unset unless env sets it."""
        base = {
            k: v for k, v in os.environ.items()
            if not k.startswith("KUBE_POLICY_") and k not in ("GITHUB_ACTIONS", "GITHUB_BASE_REF")
        }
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

    def workspace(self):
        tmp = tempfile.TemporaryDirectory(prefix="workspace with spaces ")
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        (root / "kube").mkdir()
        return root

    def application(self, root, name="example", source="manifests"):
        (root / "kube" / f"{name}.yaml").write_text(
            f"kind: Application\nmetadata:\n  name: {name}\nspec:\n"
            f"  source:\n    repoURL: https://github.com/kbve/kbve.git\n    path: {source}\n"
            "  destination:\n    namespace: example\n"
        )
        (root / source).mkdir(exist_ok=True)
        (root / source / "config.yaml").write_text(
            "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: synthetic\n"
        )

    def test_external_roots_are_explicit_and_unambiguous(self):
        root = self.workspace()
        for value in ("", ".", "missing", str(root / "gone"), str(self.root), str(self.root.parent), "/"):
            for cmd in [py("shared_ip")] + ([sh("check")] if SH else []):
                with self.subTest(value=value, cmd=cmd[1]):
                    r = self.run_in(cmd, KUBE_POLICY_WORKSPACE=value)
                    self.assertEqual(r.returncode, 1)
                    self.assertIn("KUBE_POLICY_WORKSPACE", r.stderr)

    def test_external_missing_trees_never_skip_or_fall_back(self):
        root = self.workspace()
        (root / "kube").rmdir()
        cmds = [py(n) for n in ("shared_ip", "gateway_log", "pg_extensions", "lfs_gc", "cloudflare_ranges")]
        cmds += [py("render", "out")]
        if SH:
            cmds += [sh("check")] + [sh(f"{n}-alerts-test") for n in ALERTS]
        for cmd in cmds:
            with self.subTest(cmd=cmd[1]):
                r = self.run_in(cmd, KUBE_POLICY_WORKSPACE=str(root))
                self.assertEqual(r.returncode, 1)
                self.assertNotIn("SKIP", r.stdout)

    def test_external_standalone_checks_read_the_selected_tree(self):
        root = self.workspace()
        r = self.run_in(py("shared_ip"), KUBE_POLICY_WORKSPACE=str(root))
        self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))
        r = self.run_in(py("gateway_log"), KUBE_POLICY_WORKSPACE=str(root))
        self.assertEqual(r.returncode, 1)
        self.assertIn("no Envoy Gateway GatewayClass found", r.stderr)
        r = self.run_in(py("pg_extensions"), KUBE_POLICY_WORKSPACE=str(root))
        self.assertIn(f"{root / 'kube'}: no cluster", r.stderr)
        (root / "kube/forgejo").mkdir()
        (root / "kube/forgejo/application.yaml").write_text(
            "spec:\n  sources:\n  - chart: forgejo\n    helm:\n      valuesObject:\n"
            "        gitea:\n          config:\n            cron.gc_lfs:\n              ENABLED: false\n"
        )
        r = self.run_in(py("lfs_gc"), KUBE_POLICY_WORKSPACE=str(root))
        self.assertEqual(r.returncode, 0, r.stderr)
        for value in ("../escape", str(root)):
            r = self.run_in(py("shared_ip", value), KUBE_POLICY_WORKSPACE=str(root))
            self.assertEqual(r.returncode, 1)
        (root / "other").mkdir()
        r = self.run_in(py("shared_ip"), KUBE_POLICY_WORKSPACE=str(root), KUBE_POLICY_DIR="other")
        self.assertEqual((r.returncode, r.stdout, r.stderr), (0, "", ""))
        for value in ("../escape", str(root)):
            r = self.run_in(py("shared_ip"), KUBE_POLICY_WORKSPACE=str(root), KUBE_POLICY_DIR=value)
            self.assertEqual(r.returncode, 1)
        for name in ("shared_ip", "gateway_log", "pg_extensions", "lfs_gc", "cloudflare_ranges"):
            r = self.run_in(py(name), KUBE_POLICY_WORKSPACE=str(root), KUBE_POLICY_DIR="gone")
            self.assertEqual(r.returncode, 1)

    def test_external_render_and_diff_use_only_workspace_history(self):
        root = self.workspace()
        self.application(root)
        self.application(root, "untouched", "other-manifests")
        env = dict(KUBE_POLICY_WORKSPACE=str(root))
        out = str(root / "rendered")
        r = self.run_in(py("render", out, "--changed", "HEAD"), **env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("--changed requires", r.stderr)
        r = self.run_in(py("render", out, "--changed"), **env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("--changed requires", r.stderr)
        subprocess.run(["git", "init", "-q", str(root)], check=True)
        def git(*args):
            return subprocess.run(["git", "-c", "user.name=Synthetic", "-c", "user.email=synthetic@example.invalid",
                                   "-C", str(root), *args], check=True, capture_output=True, text=True).stdout.strip()
        git("add", "kube", "manifests", "other-manifests")
        git("commit", "-qm", "fixture")
        base = git("rev-parse", "HEAD")
        r = self.run_in(py("render", out, "--changed", base), GIT_DIR=str(root / ".git"), **env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("rejects Git directory overrides", r.stderr)
        (root / "manifests/config.yaml").write_text("apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: changed\n")
        git("add", "manifests")
        git("commit", "-qm", "change")
        r = self.run_in(py("render", out, "--changed", base), **env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("1/1 apps rendered", r.stdout)
        self.assertIn("name: changed", (root / "rendered/example.yaml").read_text())
        self.assertFalse((root / "rendered/untouched.yaml").exists())
        r = self.run_in(py("render", out, "--changed", "missing-base"), **env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("--changed requires", r.stderr)

    @unittest.skipUnless(SH, "sh")
    def test_external_shell_checks_use_workspace_and_ignore_github_base(self):
        root = self.workspace()
        self.application(root)
        bin_dir = root / "bin"
        bin_dir.mkdir()
        fake = bin_dir / "kyverno"
        fake.write_text('#!/bin/sh\n[ "$1" = apply ] && [ "$2" = "$KUBE_POLICY_WORKSPACE/kube/kyverno/policies/nodes-proxy-grant.yaml" ]\n')
        fake.chmod(0o755)
        r = self.run_in(sh("check"), KUBE_POLICY_WORKSPACE=str(root), GITHUB_BASE_REF="dev",
                        PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("1/1 apps rendered", r.stdout)
        for name, manifest in (("rabbitmq", "rabbitmq/manifests/rabbitmq-monitoring.yaml"),
                               ("vibeshine", "kbve/manifests/dashboard-proxy-monitoring.yaml"),
                               ("longhorn", "storage/manifests/longhorn-monitoring.yaml")):
            path = root / "kube" / manifest
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("apiVersion: monitoring.coreos.com/v1\nkind: PrometheusRule\nmetadata:\n  name: synthetic\nspec:\n    groups: []\n")
            fake = bin_dir / "promtool"
            fake.write_text('#!/bin/sh\n[ -f "$3" ] && grep -q "groups: \\[\\]" "$(dirname "$3")/rules.yaml"\n')
            fake.chmod(0o755)
            r = self.run_in(sh(f"{name}-alerts-test"), KUBE_POLICY_WORKSPACE=str(root),
                            PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}")
            self.assertEqual(r.returncode, 0, r.stderr)

    def test_external_symlinks_and_local_source_escapes_are_rejected(self):
        root = self.workspace()
        outside = self.workspace()
        try:
            (root / "kube/escape").symlink_to(outside, target_is_directory=True)
        except OSError:
            self.skipTest("symlinks unavailable")
        for cmd in [py("shared_ip"), py("render", str(root / "out"))] + ([sh("check")] if SH else []):
            r = self.run_in(cmd, KUBE_POLICY_WORKSPACE=str(root))
            self.assertEqual(r.returncode, 1)
            self.assertIn("escapes KUBE_POLICY_WORKSPACE", r.stderr)
        (root / "kube/escape").unlink()
        self.application(root)
        app = root / "kube/example.yaml"
        app.write_text(app.read_text().replace("path: manifests", "path: ../escape"))
        r = self.run_in(py("render", str(root / "out")), KUBE_POLICY_WORKSPACE=str(root))
        self.assertEqual(r.returncode, 1)
        self.assertIn("escapes KUBE_POLICY_WORKSPACE", r.stderr)

    @unittest.skipUnless(SH, "sh")
    def test_external_helm_value_refs_stay_in_the_workspace(self):
        root = self.workspace()
        (root / "chart").mkdir()
        (root / "chart/Chart.yaml").write_text("name: synthetic\nversion: 0.1.0\n")
        (root / "settings.yaml").write_text("kind: ConfigMap\nmetadata:\n  name: workspace-values\n")
        app = root / "kube/chart.yaml"
        app.write_text(
            "kind: Application\nmetadata:\n  name: chart\nspec:\n"
            "  sources:\n  - repoURL: https://github.com/kbve/kbve.git\n"
            "    path: chart\n    helm:\n      valueFiles:\n      - $values/settings.yaml\n"
            "  - repoURL: https://github.com/kbve/kbve.git\n    ref: values\n"
            "  destination:\n    namespace: example\n"
        )
        bin_dir = root / "bin"
        bin_dir.mkdir()
        fake = bin_dir / "helm"
        fake.write_text('#!/bin/sh\nwhile [ "$#" -gt 0 ]; do if [ "$1" = -f ]; then cat "$2"; exit; fi; shift; done\nexit 1\n')
        fake.chmod(0o755)
        env = dict(KUBE_POLICY_WORKSPACE=str(root), PATH=f"{bin_dir}{os.pathsep}{os.environ['PATH']}")
        r = self.run_in(py("render", str(root / "out")), **env)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("name: workspace-values", (root / "out/chart.yaml").read_text())
        app.write_text(app.read_text().replace("$values/settings.yaml", "$values/../escape.yaml"))
        r = self.run_in(py("render", str(root / "out")), **env)
        self.assertEqual(r.returncode, 1)
        self.assertIn("escapes KUBE_POLICY_WORKSPACE", r.stderr)


if __name__ == "__main__":
    unittest.main()
