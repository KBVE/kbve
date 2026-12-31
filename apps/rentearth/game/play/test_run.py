"""The runner, played against a stand-in for the game that opens no window."""

import contextlib
import importlib.util
import io
import json
import os
import pathlib
import re
import socket
import sys
import tempfile
import tomllib
import unittest
from unittest import mock

HERE = pathlib.Path(__file__).resolve().parent
sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location("run", HERE / "run.py")
run = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(run)

# Serves the drive port as the game does: KeyW held takes the walker 1 m a
# state read, and FAKE names a way to go wrong. Its token is in no file but
# the one it hands over.
GAME = '''#!%s -I
import http.server, json, os, secrets, sys
fake = os.environ.get("RENTEARTH_FAKE", "")
costs = os.environ["RENTEARTH_COSTS_LOG"]
seen = open(os.path.join(os.path.dirname(costs), "seen.jsonl"), "w")
own = {k: v for k, v in os.environ.items() if k.startswith("RENTEARTH_")}
seen.write(json.dumps(own) + "\\n")
with open(costs, "w") as log:
    for ms in (10, 30, 12):
        log.write(json.dumps({"frames": 60, "frame_ms": [ms, ms, ms]}) + "\\n")
state = {"ready": True, "at": 0, "held": []}
token = secrets.token_hex(32)
with open(os.open(costs.replace(".jsonl", ".token"), os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as left:
    left.write("X-Rentearth-Token: " + token + "\\n")
class Drive(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_GET(self):
        route, _, query = self.path.partition("?")
        wanted = "GET" if route == "/state" else "POST"
        if fake == "locked" or self.headers["X-Rentearth-Token"] != token or self.command != wanted or self.headers["Origin"]:
            return self.send_error(403)
        seen.write(json.dumps(self.path) + "\\n")
        seen.flush()
        said = {"ok": True}
        if route == "/state":
            state["at"] += "KeyW" in state["held"]
            said = state
        elif route == "/hold":
            state["held"].append(query.removeprefix("key="))
        elif route == "/release":
            state["held"].clear()
        elif route == "/press" and query == "key=Nope":
            said = {"ok": False, "error": "not understood"}
        elif route == "/press" and fake == "panic":
            print("thread 'main' panicked at src/lib.rs", flush=True)
            os._exit(101)
        elif route == "/press" and fake == "error":
            print("2026 ERROR rentearth: a fault", flush=True)
        body = json.dumps(said).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    do_POST = do_GET
http.server.HTTPServer(("127.0.0.1", int(os.environ["RENTEARTH_COSTS"])), Drive).serve_forever()
''' % sys.executable


class Played(unittest.TestCase):
    runs = 0

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = pathlib.Path(folder.name)
        game = self.dir / "game"
        game.write_text(GAME)
        game.chmod(0o755)
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            port = free.getsockname()[1]
        for name, value in {"OUT": self.dir / "out", "BIN": game, "PORT": port, "POLL": 0.01}.items():
            patch = mock.patch.object(run, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def play(self, *steps, machine=None, fake="", **scenario):
        scenario = {"step": list(steps), "load": 20, "env": {"RENTEARTH_FAKE": fake}, **scenario}
        self.runs += 1
        self.played = run.Run(f"test-{self.runs}", scenario, machine or {}, False)
        with contextlib.redirect_stdout(io.StringIO()):
            self.played.play()
        env, *asked = map(json.loads, (self.played.out / "seen.jsonl").read_text().splitlines())
        return env, [route for route in asked if route != "/state"]

    def fails(self, words, *steps, **kwargs):
        with self.assertRaisesRegex(run.Failed, words):
            self.play(*steps, **kwargs)
        self.assertIn("FAILED", (self.played.out / "timeline.txt").read_text())

    def test_steps_are_sent_in_order_and_a_held_key_let_go(self):
        _, asked = self.play(
            {"hold": "KeyW", "until": "state.at > 3", "within": 10},
            {"hold": "MouseRight", "move": [120, -40]},
            {"release": "all", "ask": "/look?yaw=90", "expect": ["state.ready", "state.at > 3"]},
        )
        self.assertEqual(
            asked,
            ["/hold?key=KeyW", "/release?key=KeyW", "/hold?key=MouseRight",
             "/move?x=120&y=-40", "/release", "/look?yaw=90"],
        )
        self.assertIsNotNone(self.played.game.poll())

    def test_a_run_keeps_nothing_and_never_names_the_players_own_files(self):
        with mock.patch.dict(os.environ, {name: "/the/players/own" for name in run.OWN}):
            env, _ = self.play()
        self.assertEqual(env["RENTEARTH_SAVE"], "0")
        self.assertNotIn("/the/players/own", env.values())
        for name in ("RENTEARTH_SETTINGS", "RENTEARTH_UI_STATE"):
            self.assertEqual(pathlib.Path(env[name]).parent, self.played.out)

    def test_a_named_save_is_played_from_a_copy(self):
        env, _ = self.play(save="over-home")
        copy = pathlib.Path(env["RENTEARTH_SAVE"])
        self.assertEqual(copy, self.played.out / "save")
        self.assertEqual(
            (copy / "world.json").read_bytes(), (HERE / "saves/over-home/world.json").read_bytes()
        )

    def test_a_run_fails_on_what_goes_wrong(self):
        self.fails("expected state.at > 5", {"expect": "state.at > 5"})
        self.fails("within 0.1 s", {"until": "state.at > 5", "within": 0.1})
        self.fails("Nope: not understood", {"press": "Nope"})
        self.fails("panicked", {"press": "KeyC"}, fake="panic")
        self.fails("a fault", {"press": "KeyC"}, fake="error")

    def test_the_budget_is_the_median_frame_and_a_scenarios_own_comes_first(self):
        self.play(machine={"budget_ms": 12})
        self.fails("past the budget's 11", machine={"budget_ms": 11})
        self.play(machine={"budget_ms": 11}, budget={"frame_ms": 13})

    def test_the_token_is_left_in_no_file_and_no_proxy_is_asked(self):
        proxied = {"http_proxy": "http://127.0.0.1:9", "HTTP_PROXY": "http://127.0.0.1:9"}
        with mock.patch.dict(os.environ, proxied):
            env, _ = self.play({"press": "KeyC"})
        (token,) = self.played.key.values()
        self.assertEqual(len(token), 64)
        self.assertNotIn(token, str(env) + str(self.played.game.args))
        self.assertFalse(self.played.token.exists())
        for path in self.played.out.rglob("*"):
            if path.is_file():
                self.assertNotIn(token.encode(), path.read_bytes(), path.name)

    def test_a_run_refused_by_the_port_fails_at_once(self):
        self.fails("/state: HTTP Error 403", fake="locked")

    def test_a_shot_is_asked_for_by_name(self):
        _, asked = self.play({"shot": "helm"}, {"shot": "../up"})
        self.assertEqual(asked, ["/shot?name=helm", "/shot?name=..%2Fup"])

    def test_a_port_already_served_is_not_played(self):
        with socket.create_server(("127.0.0.1", run.PORT)):
            self.fails("is taken")
        self.assertIsNone(self.played.game)


class Machines(unittest.TestCase):
    def named(self, text):
        with tempfile.TemporaryDirectory() as folder:
            (pathlib.Path(folder) / "machines").mkdir()
            (pathlib.Path(folder) / "machines/x.toml").write_text(text)
            with mock.patch.object(run, "HERE", pathlib.Path(folder)):
                return run.machine(["--machine=x"])

    def test_a_machine_is_read_and_a_slip_in_one_refused(self):
        self.assertEqual(self.named("budget_ms = 9.5")["budget_ms"], 9.5)
        for text in ("budget = 9", 'budget_ms = "9"', '[env]\nRENTEARTH_SAVE = "x"'):
            with self.assertRaises(SystemExit):
                self.named(text)
        with self.assertRaises(SystemExit):
            run.machine(["--machine=no-such"])

    def test_the_machines_kept_name_scenarios_there_are_and_no_one(self):
        scenarios = [path.stem for path in (HERE / "scenarios").glob("*.toml")]
        for path in (HERE / "machines").glob("*.toml"):
            on = run.machine([f"--machine={path.stem}"])
            for name in on["scenarios"]:
                self.assertTrue(run.fnmatch.filter(scenarios, name), f"{path.name}: {name}")
            self.assertTrue(all(name.startswith("RENTEARTH_") for name in on["env"]))
            self.assertIsNone(re.search(r"/Users/|/home/|@|\.local\b|\d+\.\d+\.\d+\.\d+", path.read_text()))

    def test_every_step_is_one_the_runner_plays(self):
        parts = {"say", "release", "weather", "ask", "click", "click_near", "hold", "press", "move",
                 "for", "every", "until", "within", "let_go", "expect", "shot"}
        for path in (HERE / "scenarios").glob("*.toml"):
            steps = tomllib.loads(path.read_text())["step"]
            for step in steps:
                self.assertLessEqual(set(step), parts, path.name)
            shots = [step["shot"] for step in steps if "shot" in step]
            self.assertEqual(len(shots), len(set(shots)), path.name)
            for shot in shots:
                self.assertRegex(shot, r"^[A-Za-z0-9_-]{1,64}$", path.name)


if __name__ == "__main__":
    unittest.main()
