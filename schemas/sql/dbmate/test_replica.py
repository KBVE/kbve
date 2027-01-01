"""replica.sh keeps to the server it started: run with `python3 test_replica.py`."""

import os
import pathlib
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
OUTSIDE = {
    "PGHOSTADDR": "192.0.2.1",
    "PGSERVICE": "elsewhere",
    "PGOPTIONS": "-c x.y=z",
    "DBMATE_MIGRATIONS_TABLE": "elsewhere",
}


class ReplicaTest(unittest.TestCase):
    def migrate(self, reached):
        """What dbmate was given, when the replica is server 1 and psql reaches `reached`."""
        with tempfile.TemporaryDirectory() as tmp:
            seen = pathlib.Path(tmp, "seen")
            given = "".join(f"${{{name}-}}" for name in OUTSIDE)
            for name, body in (
                ("docker", "echo 'Database system identifier:           1'"),
                ("psql", f"echo '{reached}'"),
                ("dbmate", f'{{ echo "$@"; echo "$DATABASE_URL"; echo "outside:{given}"; }} > "{seen}"'),
            ):
                stub = pathlib.Path(tmp, name)
                stub.write_text(f"#!/bin/sh\n{body}\n")
                stub.chmod(0o755)
            env = {**os.environ, **OUTSIDE, "PATH": f"{tmp}:{os.environ['PATH']}"}
            env.pop("REPLICA", None)
            out = subprocess.run(
                ["bash", "-c", "set -euo pipefail; . ./replica.sh; migrate x 54321 migrations"],
                cwd=HERE, env=env, capture_output=True, text=True,
            )
            return out, seen.read_text() if seen.exists() else None

    def test_nothing_from_outside_reaches_dbmate(self):
        out, seen = self.migrate("1")
        self.assertEqual(out.returncode, 0, out.stderr)
        self.assertIn("outside:\n", seen)
        self.assertIn("--env-file /dev/null", seen)
        self.assertIn("@127.0.0.1:54321/supabase?", seen)

    def test_another_server_is_not_migrated(self):
        for reached in ("2", ""):
            with self.subTest(reached):
                out, seen = self.migrate(reached)
                self.assertEqual(out.returncode, 1)
                self.assertIn("STOPPED", out.stderr)
                self.assertIsNone(seen)


if __name__ == "__main__":
    unittest.main()
