import base64
import os
import platform
import subprocess
import tempfile
import unittest
import zlib
from collections import namedtuple
from pathlib import Path

SCRIPT = Path(__file__).with_name("login.sh")
DATA = "Library/Application Support/Steam" if platform.system() == "Darwin" else ".local/share/Steam"
KEY = f"{zlib.crc32(b'builder'):x}1"
# A config.vdf as steamcmd leaves it, with a second account that must stay here.
CONFIG = """
"InstallConfigStore"
{
    "Software" { "Valve" { "Steam" {
        "MTBF" "1234"
        "Accounts" {
            "builder" { "SteamID" "1" }
            "bystander" { "SteamID" "2" }
        }
        "ConnectCache" {
            "@KEY@" "builder-token"
            "deadbeef1" "bystander-token"
        }
    } } }
    "Authentication" { "RememberedMachineID" { "@KEY@" "builder-machine" } }
}
""".replace("@KEY@", KEY)
# The first call is the login here; the second is the trimmed copy, alone in its home.
STEAMCMD = """#!/bin/sh
echo "$*" >> "$FAKE_OUT/steamcmd.calls"
case "$*" in
    *NoPromptForPassword*)
        cp "$HOME/$FAKE_DATA/config/config.vdf" "$FAKE_OUT/trimmed.vdf"
        echo "Logging in user 'builder' [U:1:1] to Steam Public...OK"
        exit "${FAKE_STEAMCMD_EXIT:-0}" ;;
esac
"""
GH = """#!/bin/sh
case "$3" in
    STEAM_LOGIN_ENV_CONFIG_VDF) printf '%s\\n' "$@" > "$FAKE_OUT/gh.args"; cat > "$FAKE_OUT/gh.stdin" ;;
    *) cat > "$FAKE_OUT/$3" ;;
esac
if [ "${FAKE_GH_EXIT:-0}" = 0 ]; then echo "Set Actions secret"; else echo "HTTP 403: nope"; fi
exit "${FAKE_GH_EXIT:-0}"
"""
Run = namedtuple("Run", "code out gh_args gh_stdin calls trimmed username key")


class Login(unittest.TestCase):
    def login(self, *args, script=SCRIPT, **env):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            home, bin_, out = root / "home", root / "bin", root / "out"
            (home / DATA / "config").mkdir(parents=True)
            (home / DATA / "config" / "config.vdf").write_text(CONFIG)
            bin_.mkdir()
            out.mkdir()
            for name, body in (("steamcmd", STEAMCMD), ("gh", GH)):
                (bin_ / name).write_text(body)
                (bin_ / name).chmod(0o755)
            full = {
                "PATH": f"{bin_}{os.pathsep}{os.environ['PATH']}",
                "HOME": str(home),
                "FAKE_OUT": str(out),
                "FAKE_DATA": DATA,
                "STEAM_SECRET_ENV": "",
                **env,
            }
            run = subprocess.run(["bash", str(script), *args], env=full, capture_output=True, text=True, stdin=subprocess.DEVNULL)

            def read(name):
                path = out / name
                return path.read_text() if path.exists() else None

            return Run(run.returncode, run.stdout + run.stderr, read("gh.args"), read("gh.stdin"), read("steamcmd.calls"), read("trimmed.vdf"), read("STEAM_LOGIN_ENV_USERNAME"), read("STEAM_LOGIN_ENV_WEB_API_KEY"))

    def test_there_is_no_default_account(self):
        run = self.login(STEAM_SECRET_REPO="example/repo")
        self.assertEqual(run.code, 1)
        self.assertIn("no account", run.out)
        self.assertIsNone(run.calls)

    def test_check_logs_in_and_changes_nothing(self):
        run = self.login("--check", "builder", STEAM_SECRET_ENV="")
        self.assertEqual(run.code, 0, run.out)
        self.assertIn("login works", run.out)
        self.assertEqual(len(run.calls.splitlines()), 1)
        self.assertIsNone(run.gh_args)

    def test_only_that_accounts_login_goes_to_the_secret_and_is_not_printed(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo")
        self.assertEqual(run.code, 0, run.out)
        self.assertEqual(run.gh_args.split(), ["secret", "set", "STEAM_LOGIN_ENV_CONFIG_VDF", "--repo", "example/repo", "--env", "steam-login"])
        self.assertNotIn("\n", run.gh_stdin)
        sent = base64.b64decode(run.gh_stdin).decode()
        self.assertEqual(sent, run.trimmed)
        for kept in ('"MTBF"', "builder-token", "builder-machine"):
            self.assertIn(kept, sent)
        self.assertNotIn("bystander", sent)
        self.assertNotIn(run.gh_stdin, run.out)
        self.assertIn("set on example/repo", run.out)

    def test_the_account_goes_along_and_no_key_is_set_unasked(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo")
        self.assertEqual((run.username, run.key), ("builder", None))

    def test_a_publisher_key_is_set_and_not_printed(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", STEAM_WEB_API_KEY="0123456789ABCDEF" * 2 + "\n")
        self.assertEqual(run.code, 0, run.out)
        self.assertEqual(run.key, "0123456789ABCDEF" * 2)
        self.assertNotIn(run.key, run.out)

    def test_what_is_no_publisher_key_is_refused_and_not_printed(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", STEAM_WEB_API_KEY="not-a-key")
        self.assertEqual(run.code, 1)
        self.assertIsNone(run.key)
        self.assertNotIn("not-a-key", run.out)

    def test_the_fixed_environment_can_be_explicitly_named(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", STEAM_SECRET_ENV="steam-login")
        self.assertEqual(run.code, 0, run.out)
        self.assertEqual(run.gh_args.split()[-2:], ["--env", "steam-login"])

    def test_different_environment_refuses_before_login_or_secret_write(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", STEAM_SECRET_ENV="release")
        self.assertEqual(run.code, 1)
        self.assertIn("STEAM_SECRET_ENV must be steam-login", run.out)
        self.assertIsNone(run.calls)
        self.assertIsNone(run.gh_args)

    def test_the_repository_is_the_origin_remote(self):
        with tempfile.TemporaryDirectory() as tmp:
            checkout = Path(tmp)
            (checkout / "tools" / "steam").mkdir(parents=True)
            copy = checkout / "tools" / "steam" / "login.sh"
            copy.write_text(SCRIPT.read_text())
            subprocess.run(["git", "init", "-q", str(checkout)], check=True, capture_output=True)
            subprocess.run(
                ["git", "-C", str(checkout), "remote", "add", "origin", "git@github.com:example/steam-test.git"],
                check=True,
                capture_output=True,
            )
            run = self.login("builder", script=copy)
        self.assertEqual(run.code, 0, run.out)
        self.assertEqual(run.gh_args.split()[-4:], ["--repo", "example/steam-test", "--env", "steam-login"])

    def test_a_refused_trimmed_login_leaves_the_secret_alone(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", FAKE_STEAMCMD_EXIT="5")
        self.assertEqual(run.code, 1)
        self.assertIn("steamcmd refused the trimmed login", run.out)
        self.assertIsNone(run.gh_args)

    def test_a_refusal_from_github_shows_its_answer_and_not_the_value(self):
        run = self.login("builder", STEAM_SECRET_REPO="example/repo", FAKE_GH_EXIT="1")
        self.assertEqual(run.code, 1)
        self.assertIn("GitHub refused the update", run.out)
        self.assertIn("HTTP 403: nope", run.out)
        self.assertNotIn(run.gh_stdin, run.out)


if __name__ == "__main__":
    unittest.main()
