"""rotate-symbol-archive-password.sh with every outside program faked and made-up data."""

import base64
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import kube_tree

SCRIPT = Path(__file__).resolve().parents[2] / kube_tree.NAME / "chuckrpg/rotate-symbol-archive-password.sh"
NOTICE = '{"type":"message","message":"Detected an AI agent environment, printing as NDJSON."}\n'
OLD = "made-up-outgoing-password"
NEW = "made-up-incoming-password"
FAKES = {
    "kubectl": '''case "$*" in
"get secret"*) echo "$*" >> "$BOX/asked"; cat "$BOX/answer"; exit "$(cat "$BOX/code")" ;;
"create secret"*) cat ;;
"config current-context") echo made-up-context ;;
apply*) echo apply >> "$BOX/changed" ;;
esac''',
    "kubeseal": 'echo kubeseal >> "$BOX/changed"; echo sealed; cat >/dev/null',
    "gh": 'echo gh >> "$BOX/changed"; cat >/dev/null',
    "openssl": "echo %s" % NEW,
}


@unittest.skipUnless(SCRIPT.is_file(), f"{SCRIPT.name} is in the kube tree, which this checkout lacks")
@unittest.skipUnless(shutil.which("bash"), "bash")
class SymbolPassword(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        # The names are the script's own, so this file does not repeat them.
        text = SCRIPT.read_text()
        cls.secret = re.search(r'^SECRET_NAME="([^"]+)"', text, re.M)[1]
        cls.sealed = re.search(r'^OUTPUT_FILE="\$\{SCRIPT_DIR\}/([^"]+)"', text, re.M)[1]
        cls.live = f"{cls.secret}=" + base64.b64encode(OLD.encode()).decode()

    def rotate(self, answer, *args, code=0, sealed="outgoing"):
        """`answer` and `code` are what `kubectl get secret` gives, `sealed` what the sealed file holds.
        Returns the run, the programs that changed something, and the sealed file after it."""
        with tempfile.TemporaryDirectory() as tmp:
            box = Path(tmp)
            file = box / self.sealed
            file.parent.mkdir(parents=True)
            if sealed is not None:
                file.write_text(sealed)
            (box / "bin").mkdir()
            script = shutil.copy(SCRIPT, box)
            (box / "answer").write_text(answer)
            (box / "code").write_text(str(code))
            for name, body in FAKES.items():
                (box / "bin" / name).write_text(f"#!/bin/sh\n{body}\n")
                (box / "bin" / name).chmod(0o755)
            r = subprocess.run(
                ["bash", str(script), *args],
                env={"PATH": f"{box}/bin:/usr/bin:/bin", "BOX": tmp},
                capture_output=True, text=True, timeout=60,
            )
            self.assertIn("--ignore-not-found", (box / "asked").read_text())
            changed = box / "changed"
            after = file.read_text() if file.exists() else None
            return r, changed.read_text().split() if changed.exists() else [], after

    def test_the_outgoing_password_is_printed_before_a_rotation(self):
        r, changed, _ = self.rotate(self.live, "--apply")
        self.assertEqual((r.returncode, changed), (0, ["kubeseal", "apply", "gh"]), r.stderr)
        self.assertLess(r.stdout.index(OLD), r.stdout.index(NEW))

    def test_no_sealed_file_and_no_secret_is_a_first_issue(self):
        r, changed, after = self.rotate("", sealed=None)
        self.assertEqual((r.returncode, changed, after), (0, ["kubeseal", "gh"], "sealed\n"), r.stderr)
        self.assertIn("No live", r.stdout)

    def test_a_sealed_password_that_is_not_live_stops_before_anything_changes(self):
        for args in ((), ("--no-seal",), ("--no-github",), ("--apply",)):
            with self.subTest(args=args):
                r, changed, after = self.rotate("", *args)
                self.assertEqual((r.returncode, r.stdout, changed, after), (1, "", [], "outgoing"))
                self.assertIn("context made-up-context has no live", r.stderr)
                self.assertIn("not applied yet", r.stderr)

    def test_only_the_flag_goes_on_without_the_outgoing_password(self):
        r, changed, after = self.rotate("", "--without-outgoing")
        self.assertEqual((r.returncode, changed, after), (0, ["kubeseal", "gh"], "sealed\n"), r.stderr)
        r, changed, after = self.rotate(self.live, "--without-outgoing", code=1)
        self.assertEqual((r.returncode, changed, after), (1, [], "outgoing"))

    def test_a_secret_that_could_not_be_read_stops_before_anything_changes(self):
        cases = {
            "kubectl failed": ("", 1),
            "kubectl failed after an answer": (self.live, 1),
            "a notice before the value": (NOTICE + self.live, 0),
            "a notice and no secret": (NOTICE, 0),
            "a notice within the value": (self.live.replace("=", "=" + NOTICE, 1), 0),
            "no such key": (f"{self.secret}=", 0),
            "not base64": (f"{self.secret}=not base64", 0),
            "cut short": (self.live[:-1], 0),
        }
        for what, (answer, code) in cases.items():
            for args in ((), ("--show-current",)):
                with self.subTest(what, args=args):
                    r, changed, after = self.rotate(answer, *args, code=code)
                    self.assertEqual((r.returncode, r.stdout, changed, after), (1, "", [], "outgoing"))
                    self.assertIn("could not be read", r.stderr)
                    self.assertNotIn(self.live.split("=", 1)[1], r.stderr)

    def test_show_current_tells_the_password_from_no_secret(self):
        r, changed, _ = self.rotate(self.live, "--show-current")
        self.assertEqual((r.returncode, r.stdout, changed), (0, OLD + "\n", []))
        r, changed, _ = self.rotate("", "--show-current")
        self.assertEqual((r.returncode, r.stdout, changed), (1, "", []))
        self.assertIn("of context made-up-context", r.stderr)


if __name__ == "__main__":
    unittest.main()
