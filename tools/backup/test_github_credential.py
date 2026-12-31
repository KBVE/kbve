"""GitHub credential provisioning against fake Git, GitHub and Kubernetes."""

import base64
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("github_credential.py")
SECRET = "BACKUP_HOST_GITHUB_KUBECONFIG"
FAKE = r"""#!/usr/bin/env python3
import json, os, sys, time
from pathlib import Path
tool, args = Path(sys.argv[0]).name, sys.argv[1:]
out = Path(os.environ["FAKE_OUT"])
with (out / "calls").open("a") as f:
    f.write(tool + " " + " ".join(args) + "\n")
def emit(value):
    print(json.dumps(value))
if tool == "git":
    if args[:2] == ["rev-parse", "--show-toplevel"]:
        print(os.environ["FAKE_ROOT"])
    elif args[:2] == ["remote", "get-url"]:
        print("https://github.com/example/repo.git")
    elif args[:2] == ["diff", "--name-only"] and os.environ.get("FAKE_DIRTY"):
        print("tools/backup/github_credential.py")
elif tool == "gh":
    if args[:2] == ["api", "repos/example/repo"]:
        emit({"default_branch": "main"})
    elif args[:2] == ["api", "repos/example/repo/branches/main"]:
        emit({"protected": True})
    elif args[:2] == ["api", "repos/example/repo/environments/backup-host"]:
        emit({"deployment_branch_policy": {"protected_branches": not bool(os.environ.get("FAKE_UNPROTECTED"))}, "protection_rules": []})
    elif args[:2] == ["api", "repos/example/repo/actions/organization-secrets?per_page=100"]:
        emit([{"secrets": [{"name": "BACKUP_HOST_GITHUB_KUBECONFIG"}] if os.environ.get("FAKE_ORG_SECRET") else []}])
    elif args[:2] == ["secret", "list"]:
        if "--env" in args and os.environ.get("FAKE_UPLOAD_MODE") == "malformed-confirmation":
            print("not JSON")
            sys.exit(0)
        present = "--env" in args or os.environ.get("FAKE_REPO_SECRET")
        if "--env" in args and os.environ.get("FAKE_UPLOAD_MODE") == "unconfirmed":
            present = False
        emit([{"name": "BACKUP_HOST_GITHUB_KUBECONFIG"}] if present else [])
    elif args[:2] == ["secret", "set"]:
        if os.environ.get("FAKE_UPLOAD_MODE") == "rejected":
            sys.exit(1)
        (out / "sent").write_text(sys.stdin.read())
        sys.exit(1 if os.environ.get("FAKE_UPLOAD_FAIL") or os.environ.get("FAKE_UPLOAD_MODE") == "uncertain" else 0)
    else:
        sys.exit(3)
elif tool == "kubectl":
    if args[:3] == ["create", "-f", "-"]:
        (out / "anchor").write_text(sys.stdin.read())
        if os.environ.get("FAKE_WAIT_RECEIPT"):
            for _ in range(300):
                if (out / "receipt-read").exists():
                    (out / "receipt-before-create").write_text((out / "receipt-read").read_text())
                    break
                time.sleep(0.01)
            else:
                sys.exit(7)
        mode = os.environ.get("FAKE_CREATE_MODE")
        if mode == "rejected":
            sys.exit(1)
        (out / "created").write_text("candidate accepted")
        if mode == "uncertain":
            sys.exit(1)
        if mode == "malformed":
            print("not JSON")
            sys.exit(0)
        emit({"metadata": {"name": "backup-github-example", "uid": "example-uid"}})
    elif "token" in args:
        print(os.environ["FAKE_TOKEN"])
    elif "configmap" in args:
        print("example-ca")
    elif "pod" in args:
        print("Running")
    elif "can-i" in args:
        broad = "pods" in args and "pods/example-reader" not in args
        allowed = not broad or bool(os.environ.get("FAKE_WIDE"))
        print("yes" if allowed else "no")
        sys.exit(0 if allowed else 1)
"""


@unittest.skipIf(os.name == "nt", "provisioning commands run on Unix")
class GithubCredential(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.repo, self.data, self.out, self.bin = (root / n for n in ("repo", "data", "out", "bin"))
        for path in (self.repo, self.data, self.out, self.bin):
            path.mkdir()
        rows = {"targets": [{
            "runner": "BACKUP_RUNNER_HOST",
            "access": {
                "service_account_namespace": "example", "service_account": "example-account",
                "rules": [{"namespace": "example", "resources": ["pods/exec"], "resource_names": ["example-reader"]}],
            },
        }]}
        (self.data / "targets.json").write_text(json.dumps(rows))
        for name in ("git", "gh", "kubectl"):
            path = self.bin / name
            path.write_text(FAKE)
            path.chmod(0o755)
        payload = base64.urlsafe_b64encode(json.dumps({"exp": int(time.time()) + 91 * 86400}).encode()).decode().rstrip("=")
        self.env = {
            **os.environ,
            "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            "BACKUP_GITHUB_REPO": "example/repo",
            "BACKUP_HOST_SERVER": "https://example.invalid:6443",
            "BACKUP_DATA_DIR": str(self.data),
            "FAKE_ROOT": str(self.repo),
            "FAKE_OUT": str(self.out),
            "FAKE_TOKEN": f"header.{payload}.example-signature",
        }

    def run_script(self, **env):
        return subprocess.run(
            [sys.executable, str(SCRIPT)], cwd=self.repo, env={**self.env, **env},
            capture_output=True, text=True, timeout=60,
        )

    def calls(self):
        path = self.out / "calls"
        return path.read_text().splitlines() if path.exists() else []

    def assert_receipt(self, result):
        output = result.stdout + result.stderr
        receipts = re.findall(r"^Local attempt receipt \(candidate anchor only\): ([0-9a-f]{32})$", result.stdout, re.M)
        self.assertEqual(len(receipts), 1, output)
        attempt_id = receipts[0]
        anchor = json.loads((self.out / "anchor").read_text())
        self.assertEqual(anchor["metadata"]["labels"]["kbve.com/backup-github-attempt"], attempt_id)
        self.assertIn("does not prove which credential GitHub holds", output)
        self.assertIn("cannot authorize revocation", output)
        self.assertIn("Concurrent or uncertain operations require owner coordination", output)
        for value in (
            self.env["FAKE_TOKEN"], self.env["BACKUP_HOST_SERVER"], str(self.data), str(self.repo),
            "example", "example-account", "example-ca", "example-uid",
        ):
            self.assertNotIn(value, output)
        self.assertFalse(any(
            word in line.split() for line in self.calls() for word in ("delete", "revoke")
        ))
        return attempt_id

    def test_scoped_credential_is_verified_and_written_without_revoking_others(self):
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        sent = json.loads((self.out / "sent").read_text())
        self.assertEqual(sent["users"][0]["user"]["token"], self.env["FAKE_TOKEN"])
        self.assertNotIn(self.env["FAKE_TOKEN"], result.stdout + result.stderr)
        self.assertIn(f"gh secret set {SECRET} --repo example/repo --env backup-host", self.calls())
        self.assertFalse(any(" delete " in f" {line} " for line in self.calls()))
        anchor = json.loads((self.out / "anchor").read_text())
        self.assertEqual(anchor["metadata"]["labels"]["kbve.com/backup-credential"], "host-github")
        attempt_id = self.assert_receipt(result)
        self.assertNotIn(attempt_id, (self.out / "sent").read_text())

    def test_receipt_is_flushed_before_anchor_creation(self):
        with subprocess.Popen(
            [sys.executable, str(SCRIPT)], cwd=self.repo,
            env={**self.env, "FAKE_WAIT_RECEIPT": "1"}, stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, text=True,
        ) as process:
            receipt = "".join(process.stdout.readline() for _ in range(3))
            attempt_id = receipt.splitlines()[0].rsplit(" ", 1)[-1]
            (self.out / "receipt-read").write_text(attempt_id)
            stdout, stderr = process.communicate(timeout=60)
        result = subprocess.CompletedProcess(process.args, process.returncode, receipt + stdout, stderr)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.assert_receipt(result), (self.out / "receipt-before-create").read_text())

    def test_failed_or_ambiguous_creation_keeps_candidate_correlation(self):
        for mode in ("rejected", "uncertain", "malformed"):
            with self.subTest(mode=mode):
                (self.out / "calls").unlink(missing_ok=True)
                (self.out / "created").unlink(missing_ok=True)
                result = self.run_script(FAKE_CREATE_MODE=mode)
                self.assertEqual(result.returncode, 1)
                self.assert_receipt(result)
                self.assertEqual((self.out / "created").exists(), mode != "rejected")
                self.assertFalse(any(" token " in line for line in self.calls()))
                self.assertFalse((self.out / "sent").exists())

    def test_failed_or_ambiguous_upload_keeps_candidate_correlation(self):
        for mode in ("rejected", "uncertain", "unconfirmed", "malformed-confirmation"):
            with self.subTest(mode=mode):
                (self.out / "calls").unlink(missing_ok=True)
                (self.out / "sent").unlink(missing_ok=True)
                result = self.run_script(FAKE_UPLOAD_MODE=mode)
                self.assertEqual(result.returncode, 1)
                attempt_id = self.assert_receipt(result)
                self.assertEqual((self.out / "sent").exists(), mode != "rejected")
                if (self.out / "sent").exists():
                    self.assertNotIn(attempt_id, (self.out / "sent").read_text())

    def test_attempt_ids_are_distinct_after_uncertain_creation_and_upload(self):
        ids = []
        for flags in ({}, {"FAKE_CREATE_MODE": "uncertain"}, {"FAKE_UPLOAD_MODE": "uncertain"}, {}):
            result = self.run_script(**flags)
            self.assertEqual(result.returncode, 1 if flags else 0, result.stderr)
            ids.append(self.assert_receipt(result))
        self.assertEqual(len(set(ids)), len(ids))

    def test_unsafe_scope_or_environment_stops_before_creating_a_token(self):
        for flag in ("FAKE_REPO_SECRET", "FAKE_ORG_SECRET", "FAKE_UNPROTECTED", "FAKE_DIRTY"):
            with self.subTest(flag=flag):
                result = self.run_script(**{flag: "1"})
                self.assertEqual(result.returncode, 1)
                self.assertNotIn(self.env["FAKE_TOKEN"], result.stdout + result.stderr)
                self.assertFalse((self.out / "anchor").exists())
                self.assertNotIn("Local attempt receipt", result.stdout)

    def test_wide_access_or_uncertain_upload_never_revokes_existing_credentials(self):
        for flag in ("FAKE_WIDE", "FAKE_UPLOAD_FAIL"):
            with self.subTest(flag=flag):
                (self.out / "calls").unlink(missing_ok=True)
                (self.out / "sent").unlink(missing_ok=True)
                result = self.run_script(**{flag: "1"})
                self.assertEqual(result.returncode, 1)
                self.assertNotIn(self.env["FAKE_TOKEN"], result.stdout + result.stderr)
                self.assertFalse(any(" delete " in f" {line} " for line in self.calls()))
                if flag == "FAKE_WIDE":
                    self.assertFalse((self.out / "sent").exists())

    def test_token_without_required_lifetime_is_not_uploaded(self):
        result = self.run_script(FAKE_TOKEN="header.e30.example-signature")
        self.assertEqual(result.returncode, 1)
        self.assertFalse((self.out / "sent").exists())
        self.assertFalse(any(" delete " in f" {line} " for line in self.calls()))


if __name__ == "__main__":
    unittest.main()
