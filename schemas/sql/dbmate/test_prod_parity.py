"""prod-parity.sh against a stand-in kubectl and docker: run with `python3 test_prod_parity.py`."""

import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
NOTICE = '{"type":"message","message":"Detected an AI agent environment, printing as NDJSON."}\n'


class ProdParityTest(unittest.TestCase):
    def run_with(self, name, **env):
        """`name` is what `kubectl get pods` prints; returns the result and the pods exec was asked for."""
        box = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, box)
        for f in ("prod-parity.sh", "prod-parity.sql", "prod-parity-ignore.txt"):
            shutil.copy(HERE / f, box)
        (box / "name").write_text(name)
        (box / "kubectl").write_text(
            f'#!/bin/sh\n[ "$1" = get ] && exec cat {box}/name\necho "$*" >> {box}/execs\n'
            'case "$*" in *pg_is_in_recovery*) echo t ;; *) echo "table a.b x" ;; esac\n'
        )
        (box / "docker").write_text('#!/bin/sh\necho "table a.b x"\n')
        for f in ("kubectl", "docker"):
            (box / f).chmod(0o755)
        base = {k: v for k, v in os.environ.items() if k not in ("STANDBY", "PROD_TXT", "NS")}
        out = subprocess.run(
            ["bash", str(box / "prod-parity.sh")],
            env={**base, "PATH": f"{box}:{os.environ['PATH']}", **env},
            capture_output=True,
            text=True,
        )
        execs = box / "execs"
        return out, execs.read_text() if execs.exists() else ""

    def test_a_pod_name_is_used(self):
        out, execs = self.run_with("supabase-cluster-10")
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("supabase-cluster-10 vs", out.stdout)
        self.assertIn("-n kilobase supabase-cluster-10 -c postgres", execs)

    def test_anything_else_stops_before_exec(self):
        for name in (NOTICE + "supabase-cluster-10", "", "a b", "-n"):
            with self.subTest(name):
                out, execs = self.run_with(name)
                self.assertEqual((out.returncode, execs), (2, ""), out.stderr)
                self.assertIn("not a pod name", out.stderr)

    def test_a_given_standby_is_checked_too(self):
        out, execs = self.run_with("supabase-cluster-10", STANDBY="no pod")
        self.assertEqual((out.returncode, execs), (2, ""), out.stderr)


if __name__ == "__main__":
    unittest.main()
