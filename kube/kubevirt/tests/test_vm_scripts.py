"""Runs the VM scripts out of their ConfigMaps against a fake kubectl.

python3 -m unittest discover -s kube/kubevirt/tests   (needs PyYAML, jq, sh)
"""

import base64
import json
import os
import pathlib
import subprocess
import tempfile
import unittest

import yaml

KUBEVIRT = pathlib.Path(__file__).resolve().parents[1]

# Each call is answered from $STATE/<key>, or <key>.<n> for the nth call; no file means the call fails.
KUBECTL = r"""#!/bin/sh
echo "$*" >> "$STATE/calls"
case "$*" in
    *"replace --raw"*"/stop "*) key=stop ;;
    "delete --raw /apis/kubevirt.io/v1/namespaces/angelscript/virtualmachineinstances/windows-builder -f -")
        cat >> "$STATE/calls"; key=delete ;;
    "get vm "*) key=vm ;;
    "get vmi "*"deletionTimestamp}/{.status.phase}") key=finished ;;
    "get vmi "*creationTimestamp*) key=created ;;
    "get vmi "*"metadata.uid}/"*) key=hold ;;
    "get vmi "*"deletionTimestamp}/"*) key=wait ;;
    "get vmi "*metadata.uid*) key=uid ;;
    "get vmi "*phase*) key=phase ;;
    "get pods "*) key=pod ;;
    *"virsh list"*) key=domain ;;
    *query-vnc*) key=vnc ;;
    *guest-exec-status*) key=guest ;;
    *guest-exec*) key=pid ;;
    *guest-file*) key=file ;;
    *) echo "unexpected: $*" >&2; exit 64 ;;
esac
n=$(( $(cat "$STATE/$key.count" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$STATE/$key.count"
[ -f "$STATE/$key.$n" ] && exec cat "$STATE/$key.$n"
exec cat "$STATE/$key"
"""

# GNU `date -d`, which macOS lacks. It is 36000; the VM started at 0, or 35990 once restarted.
DATE = """#!/bin/sh
case "$*" in
    "-d started "*) echo 0 ;;
    "-d restarted "*) echo 35990 ;;
    -d*) exit 1 ;;
    *) echo 36000 ;;
esac
"""

SLEEP = '#!/bin/sh\necho "sleep $1" >> "$STATE/calls"\n'


def guest(text, exitcode=0):
    return json.dumps({"return": {"exited": True, "exitcode": exitcode,
                                  "out-data": base64.b64encode(text.encode()).decode()}})


def vnc(clients):
    return json.dumps({"return": {"enabled": True, "clients": [{"host": ""}] * clients}})


class Script(unittest.TestCase):
    def run_script(self, configmap, key, state, **env):
        script = yaml.safe_load((KUBEVIRT / configmap).read_text())["data"][key]
        with tempfile.TemporaryDirectory() as d:
            d = pathlib.Path(d)
            (d / "bin").mkdir()
            for name, body in {"kubectl": KUBECTL, "date": DATE, "sleep": SLEEP}.items():
                (d / "bin" / name).write_text(body)
                (d / "bin" / name).chmod(0o755)
            for k, v in state.items():
                if v is not None:
                    (d / k).write_text(v)
            (d / "script.sh").write_text(script)
            r = subprocess.run(
                ["sh", str(d / "script.sh")], capture_output=True, text=True, timeout=60,
                env={"PATH": f"{d / 'bin'}:{os.environ['PATH']}", "STATE": str(d),
                     "VM_NAME": "windows-builder", **env})
            calls = (d / "calls").read_text() if (d / "calls").exists() else ""
            return r, calls


class IdleShutdown(Script):
    IDLE = {"vm": "Running", "created": "started", "pod": "virt-launcher-x", "domain": "angelscript_windows-builder",
            "vnc": vnc(0), "pid": '{"return":{"pid":7}}', "guest": guest("jobs=0 rdp=0\r\n"), "stop": ""}

    def check(self, state):
        return self.run_script("keda/vm-idle-shutdown-script.yaml", "idle-shutdown.sh", {**self.IDLE, **state})

    def keeps(self, state, why):
        r, calls = self.check(state)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn(f"KEEP: {why}", r.stdout)
        self.assertNotIn("/stop", calls)

    def test_idle_vm_is_stopped_after_the_second_look(self):
        r, calls = self.check({})
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(calls.count("query-vnc"), 2)
        self.assertLess(calls.index("sleep 300"), calls.index("/stop"))

    def test_anyone_using_it_keeps_it(self):
        self.keeps({"vnc": vnc(1)}, "active VNC")
        self.keeps({"guest": guest("jobs=0 rdp=1")}, "GitLab job or RDP")
        self.keeps({"guest": guest("jobs=2 rdp=0")}, "GitLab job or RDP")

    def test_someone_arriving_between_the_looks_keeps_it(self):
        self.keeps({"vnc.2": vnc(1)}, "active VNC")
        self.keeps({"guest.2": guest("jobs=1 rdp=0")}, "GitLab job or RDP")
        self.keeps({"created.2": "restarted"}, "under idle threshold")

    def test_a_probe_that_cannot_answer_keeps_it(self):
        for key, why in {"vm": "VM not running", "created": "no VMI", "pod": "no running", "domain": "libvirt",
                         "vnc": "VNC probe failed", "pid": "guest probe did not start",
                         "guest": "GitLab job or RDP"}.items():
            with self.subTest(key):
                self.keeps({key: None}, why)
        self.keeps({"created": "not a date"}, "cannot read")
        self.keeps({"guest": guest("")}, "GitLab job or RDP")
        self.keeps({"guest": "error: agent is not responding"}, "GitLab job or RDP")

    def test_an_enabled_server_without_clients_is_idle(self):
        for reply in ('{"return":{"enabled":true}}', '{"return":{"enabled":true,"clients":null}}'):
            with self.subTest(reply):
                r, calls = self.check({"vnc": reply})
                self.assertIn("/stop", calls, r.stdout)

    def test_a_unix_socket_viewer_counts(self):
        viewer = {"host": "", "service": "", "family": "unix", "websocket": False}
        self.keeps({"vnc": json.dumps({"return": {"enabled": True, "clients": [viewer]}, "id": "libvirt-9"})},
                   "active VNC")

    def test_a_vnc_reply_that_is_not_an_answer_keeps_it(self):
        for reply in ('{"return":{"enabled":false}}', '{"return":{"enabled":false,"clients":[]}}',
                      '{"return":{}}', '{"return":null}', '{"return":{"clients":[]}}',
                      '{"return":{"enabled":true,"clients":{}}}', '{"return":{"enabled":true,"clients":0}}',
                      '{"return":{"enabled":true,"clients":false}}',
                      '{"error":{"class":"CommandNotFound","desc":"no"}}',
                      "error: monitor unavailable", "", '{"return":{"enabled":tr', vnc(0) + "trailing",
                      vnc(0) + vnc(0)):
            with self.subTest(reply):
                self.keeps({"vnc": reply}, "")

    def test_a_finished_vmi_of_a_stopped_vm_is_removed(self):
        for phase in ("Succeeded", "Failed"):
            with self.subTest(phase):
                r, calls = self.check({"vm": "Stopped", "finished": f"u1//{phase}", "delete": ""})
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertIn('{"preconditions":{"uid":"u1"}}', calls)
                self.assertNotIn("/stop", calls)

    def test_a_vmi_that_is_not_finished_is_left(self):
        for state in ({"vm": "Stopped", "finished": "u1//Running"}, {"vm": "Stopped", "finished": ""},
                      {"vm": "Stopped", "finished": None}, {"vm": "Stopped", "finished": "//"},
                      {"vm": "Stopped", "finished": "u1/2026-12-15T12:04:04Z/Succeeded"},
                      {"vm": "Starting", "finished": "u1//Succeeded"}, {"vm": None, "finished": "u1//Succeeded"}):
            with self.subTest(state):
                r, calls = self.check(state)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertNotIn("delete", calls)

    def test_a_refused_removal_fails_the_job(self):
        r, _ = self.check({"vm": "Stopped", "finished": "u1//Succeeded", "delete": None})
        self.assertNotEqual(r.returncode, 0)

    def test_a_refused_stop_fails_the_job(self):
        r, _ = self.check({"stop": None})
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("stop requested", r.stdout)


class OnBoot(Script):
    STATE = {"phase": "Running", "uid": "u1", "wait": "/Running/True", "pod": "virt-launcher-x", "domain": "d",
             "pid": '{"return":{"pid":7}}', "guest": guest("done"), "file": '{"return":3}'}
    AUTOLOGON = ("autologon/configmap.yaml", "autologon.sh")
    RUNNER = ("runner/configmap.yaml", "install-runner.sh")
    STOPPING = "2026-12-15T11:00:00Z"

    def run_each(self, state):
        for script, env in ((self.AUTOLOGON, {"ADMIN_PASSWORD": "x"}),
                            (self.RUNNER, {"RUNNER_TOKEN": "x", "RUNNER_VERSION": "1", "RUNNER_SHA256": "A"})):
            with self.subTest(script[1]):
                yield self.run_script(*script, {**self.STATE, **state}, **env)

    def test_autologon_holds_until_the_vm_goes(self):
        for gone in ("", "u2//Running/True", "u1//Succeeded/", "u1//Running/", f"u2/{self.STOPPING}/Running/"):
            with self.subTest(gone):
                state = {**self.STATE, "hold": gone, "hold.1": "u1//Running/True", "hold.2": "u1//Running/True"}
                r, calls = self.run_script(*self.AUTOLOGON, state, ADMIN_PASSWORD="x")
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                self.assertEqual(calls.count("sleep 30"), 3)

    def test_a_failed_run_fails_instead_of_holding(self):
        state = {**self.STATE, "pid": "guest agent error", "hold": "u1//Running/True"}
        r, calls = self.run_script(*self.AUTOLOGON, state, ADMIN_PASSWORD="x")
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("sleep 30", calls)

    def test_the_runner_heal_holds_until_the_vm_goes(self):
        state = {**self.STATE, "hold": "", "hold.1": "u1//Running/True"}
        r, calls = self.run_script(*self.RUNNER, state, RUNNER_TOKEN="x", RUNNER_VERSION="1", RUNNER_SHA256="A")
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls.count("sleep 30"), 2)

    def heal(self, state):
        return self.run_script(*self.RUNNER, {**self.STATE, **state}, RUNNER_TOKEN="x", RUNNER_VERSION="1",
                               RUNNER_SHA256="A")

    def test_the_runner_heal_waits_out_a_running_job(self):
        busy = guest("a job is running", exitcode=3)
        r, calls = self.heal({"guest.2": busy, "guest.3": busy, "hold": "", "hold.1": "u1//Running/True",
                              "hold.2": "u1//Running/True", "hold.3": "u1//Running/True"})
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertEqual(calls.count("sleep 60"), 2)
        self.assertEqual(calls.count("guest-file-open"), 3)
        self.assertIn("runner healthy", r.stdout)

    def test_a_heal_waiting_on_a_job_ends_with_the_boot(self):
        for gone in ("", "u1//Running/", f"u1/{self.STOPPING}/Running/True", "u2//Running/True"):
            with self.subTest(gone):
                r, calls = self.heal({"guest.2": guest("", exitcode=3), "hold": gone})
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                self.assertIn("SKIP", r.stdout)
                self.assertNotIn("runner healthy", r.stdout)
                self.assertEqual(calls.count("sleep 60"), 1)

    def test_a_failed_heal_fails(self):
        r, calls = self.heal({"guest.2": guest("", exitcode=1), "hold": "u1//Running/True"})
        self.assertNotEqual(r.returncode, 0)
        self.assertNotIn("sleep 60", calls)
        self.assertNotIn("sleep 30", calls)

    def test_a_stopping_vm_is_held_through(self):
        state = {"hold": "", "hold.1": "u1//Running/True", "hold.2": f"u1/{self.STOPPING}/Running/",
                 "hold.3": f"u1/{self.STOPPING}/Succeeded/"}
        for r, calls in self.run_each(state):
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertEqual(calls.count("sleep 30"), 4)

    def test_a_job_started_on_a_stopping_vm_ends_at_once(self):
        for wait in (self.STOPPING + "/Running/", self.STOPPING + "/Running/True", "/Succeeded/", "/Failed/", ""):
            for r, calls in self.run_each({"wait": wait, "hold": "u1//Running/True"}):
                self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
                self.assertNotIn("sleep", calls)
                self.assertNotIn("guest-exec", calls)

    def test_a_vm_that_stops_while_waiting_for_its_agent_ends_the_wait(self):
        state = {"wait.1": "/Running/", "wait.2": "/Running/False", "wait": self.STOPPING + "/Running/",
                 "hold": "u1//Running/True"}
        for r, calls in self.run_each(state):
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertEqual(calls.count("sleep 10"), 2)
            self.assertNotIn("guest-exec", calls)

    def test_a_rebooting_guest_is_waited_for(self):
        state = {"wait.1": "/Running/False", "wait.2": "/Running/", "hold": "", "hold.1": "u1//Running/True"}
        for r, calls in self.run_each(state):
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            self.assertEqual(calls.count("sleep 10"), 2)
            self.assertIn("guest-exec", calls)


if __name__ == "__main__":
    unittest.main()
