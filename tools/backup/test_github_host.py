"""GitHub host job against a fake backup binary; no cluster or real inventory."""

import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("github_host.py")
SECRET = "example-sensitive-config"
FAKE = """#!/usr/bin/env python3
import os, sys, time
from pathlib import Path
out = Path(os.environ["FAKE_OUT"])
with (out / "calls").open("a") as f:
    f.write(" ".join(sys.argv[1:]) + "\\n")
if sys.argv[1] == "run":
    (out / "kube-path").write_text(os.environ["KUBECONFIG"])
    print(Path(os.environ["KUBECONFIG"]).read_text(), flush=True)
    if os.environ.get("FAKE_WAIT"):
        (out / "started").touch()
        time.sleep(120)
    sys.exit(int(os.environ.get("FAKE_EXIT", "0")))
"""


@unittest.skipIf(os.name == "nt", "host job runs on Unix")
class GithubHost(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.home = root / "home"
        self.repo = root / "checkout"
        self.data = root / "private-data"
        self.out = root / "out"
        for path in (self.home, self.repo, self.data, self.out):
            path.mkdir()
        for name in ("targets.json", "drives.json", "inventory.toml"):
            (self.data / name).write_text("{}")
        self.kubectl = root / "kubectl"
        self.kubectl.write_text("#!/bin/sh\nexit 0\n")
        self.kubectl.chmod(0o755)
        binary = self.repo / "target/release/backup"
        binary.parent.mkdir(parents=True)
        binary.write_text(FAKE)
        binary.chmod(0o755)
        self.config = self.home / ".config/kbve/backup-github.json"
        self.config.parent.mkdir(parents=True)
        self.config.write_text(json.dumps({
            "host": "host-a", "data_dir": str(self.data), "kubectl": str(self.kubectl),
        }))
        self.config.chmod(0o600)
        self.env = {
            **os.environ,
            "HOME": str(self.home),
            "TMPDIR": str(root),
            "FAKE_OUT": str(self.out),
            "BACKUP_HOST_GITHUB_KUBECONFIG": SECRET,
        }

    def launch(self, **env):
        return subprocess.Popen(
            [sys.executable, str(SCRIPT)], cwd=self.repo, env={**self.env, **env},
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )

    def test_success_keeps_details_private_and_removes_kubeconfig(self):
        self.config.write_text(json.dumps({
            "host": "host-a", "data_dir": str(self.data), "kubectl": str(self.kubectl), "target": "one",
        }))
        process = self.launch()
        stdout, stderr = process.communicate(timeout=10)
        self.assertEqual(process.returncode, 0, stderr)
        self.assertNotIn(SECRET, stdout + stderr)
        self.assertNotIn(str(self.data), stdout + stderr)
        self.assertIn("--host host-a", (self.out / "calls").read_text())
        self.assertIn("--target one", (self.out / "calls").read_text())
        self.assertIn(SECRET, (self.home / ".local/state/kbve-backup/github-host.log").read_text())
        self.assertFalse(Path((self.out / "kube-path").read_text()).exists())

    def test_failed_backup_retries_post_hooks_without_public_details(self):
        process = self.launch(FAKE_EXIT="1")
        stdout, stderr = process.communicate(timeout=10)
        self.assertEqual(process.returncode, 1)
        self.assertNotIn(SECRET, stdout + stderr)
        self.assertEqual((self.out / "calls").read_text().splitlines()[-1], "post --host host-a")
        self.assertFalse(Path((self.out / "kube-path").read_text()).exists())

    def test_cancellation_stops_copy_and_retries_post_hooks(self):
        process = self.launch(FAKE_WAIT="1")
        deadline = time.monotonic() + 10
        while not (self.out / "started").exists() and time.monotonic() < deadline:
            time.sleep(0.05)
        self.assertTrue((self.out / "started").exists())
        process.send_signal(signal.SIGTERM)
        stdout, stderr = process.communicate(timeout=10)
        self.assertEqual(process.returncode, 1, stderr)
        self.assertNotIn(SECRET, stdout + stderr)
        self.assertEqual((self.out / "calls").read_text().splitlines()[-1], "post --host host-a")
        self.assertFalse(Path((self.out / "kube-path").read_text()).exists())

    def test_rejects_checkout_inventory_and_unprotected_config(self):
        self.config.chmod(0o644)
        process = self.launch()
        process.communicate(timeout=10)
        self.assertEqual(process.returncode, 1)
        self.assertFalse((self.out / "calls").exists())
        self.config.chmod(0o600)
        self.config.write_text(json.dumps({
            "host": "host-a", "data_dir": str(self.repo), "kubectl": str(self.kubectl),
        }))
        process = self.launch()
        process.communicate(timeout=10)
        self.assertEqual(process.returncode, 1)
        self.assertFalse((self.out / "calls").exists())


if __name__ == "__main__":
    unittest.main()
