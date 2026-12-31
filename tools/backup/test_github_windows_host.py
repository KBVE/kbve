import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


@unittest.skipUnless(os.name == "nt", "Windows host probe requires PowerShell on Windows")
class WindowsHostProbeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = Path(self.temp.name)
        self.checkout = root / "checkout"
        self.checkout.mkdir()
        self.profile = root / "profile"
        self.config_path = self.profile / ".config" / "kbve" / "backup-windows.json"
        self.config_path.parent.mkdir(parents=True)
        self.config = {"member": "test-member"}
        for key in ("data_dir", "wg_dir", "log_dir"):
            directory = root / key
            directory.mkdir()
            self.config[key] = str(directory)
        self.bin = root / "bin"
        self.bin.mkdir()
        (self.bin / "cargo.cmd").write_text(
            "@echo off\r\n"
            "echo private-probe-output-%*\r\n"
            "if \"%FAKE_CARGO_FAIL%\"==\"1\" exit /b 17\r\n"
            "exit /b 0\r\n",
            encoding="ascii",
        )
        self.env = os.environ.copy()
        self.env["USERPROFILE"] = str(self.profile)
        self.env["PATH"] = str(self.bin) + os.pathsep + self.env["PATH"]
        self.env.pop("FAKE_CARGO_FAIL", None)
        self.script = Path(__file__).with_name("github-windows-host.ps1")

    def run_probe(self):
        self.config_path.write_text(json.dumps(self.config), encoding="utf-8")
        return subprocess.run(
            ["pwsh", "-NoProfile", "-File", str(self.script)],
            cwd=self.checkout,
            env=self.env,
            capture_output=True,
            text=True,
        )

    def test_success_keeps_both_outputs_in_private_log(self):
        result = self.run_probe()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("private-probe-output", result.stdout + result.stderr)
        log = (Path(self.config["log_dir"]) / "backup-windows-github.log").read_text()
        self.assertIn("private-probe-output-run --locked -q -p backup -- whoami", log)
        self.assertIn("private-probe-output-run --locked -q -p backup -- drives", log)

    def test_failure_does_not_expose_command_output(self):
        self.env["FAKE_CARGO_FAIL"] = "1"
        result = self.run_probe()
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn("private-probe-output", result.stdout + result.stderr)
        log = (Path(self.config["log_dir"]) / "backup-windows-github.log").read_text()
        self.assertIn("private-probe-output", log)
        self.assertNotIn("-- drives", log)

    def test_rejects_checkout_paths_and_invalid_member(self):
        for key, value in (("data_dir", str(self.checkout)), ("member", "bad member")):
            with self.subTest(key=key):
                original = self.config[key]
                self.config[key] = value
                result = self.run_probe()
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn(value, result.stdout + result.stderr)
                self.assertFalse((Path(self.config["log_dir"]) / "backup-windows-github.log").exists())
                self.config[key] = original


if __name__ == "__main__":
    unittest.main()
