import base64
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("ci-login-check.sh")
CONFIG = '"InstallConfigStore" {}\n'
FAKE = """#!/bin/sh
mkdir -p "$HOME/Steam"
[ "$1" = +quit ] && exit 0
echo try >> "$HOME/tries"
cmp -s "$HOME/Steam/config/config.vdf" "$HOME/wanted" || { echo wrong config; exit 9; }
"""
OK = "echo \"Logging in user 'x' [U:1:1] to Steam Public...OK\"\n"
# As steamcmd printed it on 2026-11-23.
WARNS = "echo 'Warning: Login token expires at Fri Nov 27 13:55:03 2026'\n"


class CiLoginCheck(unittest.TestCase):
    def check(self, body, **env):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            (home / "wanted").write_text(CONFIG)
            fake = home / "steamcmd"
            fake.write_text(FAKE + body)
            fake.chmod(0o755)
            full = {
                "PATH": os.environ["PATH"],
                "HOME": tmp,
                "CI": "true",
                "STEAMCMD": str(fake),
                "STEAM_BUILDER_USER": "x",
                "STEAM_CONFIG_VDF": base64.b64encode(CONFIG.encode()).decode(),
                "STEAM_RETRY_SECONDS": "0",
                **env,
            }
            run = subprocess.run(["bash", SCRIPT], env=full, capture_output=True, text=True)
            tries = home / "tries"
            count = len(tries.read_text().splitlines()) if tries.exists() else 0
            return run.returncode, run.stdout + run.stderr, count

    def test_a_good_login_passes(self):
        code, out, tries = self.check(OK)
        self.assertEqual((code, tries), (0, 1), out)

    def test_an_expiring_login_fails_and_names_the_date(self):
        code, out, _ = self.check(WARNS)
        self.assertEqual(code, 1)
        self.assertIn("expires at Fri Nov 27 13:55:03 2026; run 'moon run steam:login'", out)

    def test_a_refused_login_fails_after_a_second_try(self):
        code, out, tries = self.check("echo 'Cached credentials not found.'; exit 5\n")
        self.assertEqual((code, tries), (1, 2))
        self.assertIn("Cached credentials not found.", out)

    def test_one_failed_try_is_forgiven(self):
        code, out, tries = self.check('[ "$(wc -l < "$HOME/tries")" -gt 1 ] || exit 5\n' + OK)
        self.assertEqual((code, tries), (0, 2), out)

    def test_it_refuses_a_workstation(self):
        code, _, tries = self.check(OK, CI="")
        self.assertEqual((code, tries), (1, 0))


if __name__ == "__main__":
    unittest.main()
