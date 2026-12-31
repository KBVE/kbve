"""Plays the game through scenarios over its drive port and fails on a step,
a panic or an ERROR line. `python3 -I play/run.py [scenario|glob ...]
[--no-build] [--no-record] [--machine=<name>]`. A machine (`play/machines/<name>.toml`, or
`RENTEARTH_MACHINE`) names its scenarios, its switches, how much longer its
waits are, and the median frame a run must keep under. A scenario with `profile = true` is built with the profile
feature, and its slow frames are said by the systems that led them. A scenario's `[budget]` may set `frame_ms`
(the median frame) and `triangles` (the most the ground drew in any second, tiles and scatter cards).

A scenario starts from a copy of the save in `play/saves/<save>/` it names,
the run's to write, or from a new game that is kept nowhere. The player's own
save, settings and windows are never read or written.

Each run leaves `target/rentearth-play/<scenario>/<when>/`: the game's log,
the costs log, the state at every step, its shots, the save as it was left,
and a film of the window (`play.mp4`, steps and errors captioned) with
`timeline.txt` saying at what second of it each happened. Runs are kept a week,
and only a scenario's last few.
"""

import json
import collections
import datetime
import fnmatch
import os
import pathlib
import shutil
import signal
import socket
import subprocess
import sys
import time
import tomllib
import urllib.error
import urllib.parse
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[2].parent
OUT = ROOT / "target" / "rentearth-play"
BIN = ROOT / "target" / "debug" / "rentearth"
PORT = 7890
KEEP_DAYS = 7
KEEP_RUNS = 5
POLL = 0.25
# Asked past any proxy the machine names, which would be shown the token.
WEB = urllib.request.build_opener(urllib.request.ProxyHandler({}))
# Seconds between a click and its next try, while what it was for has not come.
RETRY = 3
MACHINE = {"budget_ms": (int, float), "time_scale": (int, float), "scenarios": list, "env": dict}
# Switches naming a file of the player's own, which a run answers for itself.
OWN = ("RENTEARTH_SAVE", "RENTEARTH_SETTINGS", "RENTEARTH_UI_STATE", "RENTEARTH_STORY_KEPT", "RENTEARTH_QUESTS_KEPT")
OPS = {
    "==": lambda a, b: a == b,
    "!=": lambda a, b: a != b,
    "<": lambda a, b: a is not None and a < b,
    ">": lambda a, b: a is not None and a > b,
}


class Failed(Exception):
    pass


def read(state, path):
    value = state
    for part in path.removeprefix("state.").split("."):
        if isinstance(value, list) and part.isdigit():
            value = value[int(part)] if int(part) < len(value) else None
        else:
            value = value.get(part) if isinstance(value, dict) else None
    return value


def holds(state, condition):
    for op in ("==", "!=", "<", ">"):
        if f" {op} " in condition:
            path, wanted = condition.split(f" {op} ", 1)
            return OPS[op](read(state, path.strip()), json.loads(wanted))
    return bool(read(state, condition.strip()))


def all_hold(state, conditions):
    conditions = [conditions] if isinstance(conditions, str) else conditions
    return all(holds(state, c) for c in conditions)


class Run:
    def __init__(self, name, scenario, machine, record):
        self.name = name
        self.scenario = scenario
        self.machine = machine
        self.scale = machine.get("time_scale", 1.0)
        self.out = OUT / name / datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
        self.out.mkdir(parents=True)
        latest = OUT / name / "latest"
        latest.unlink(missing_ok=True)
        latest.symlink_to(self.out.name)
        self.film = self.out / "play.mp4" if record else None
        self.marks = []
        self.save = "0"
        if "save" in scenario:
            self.save = self.out / "save"
            shutil.copytree(HERE / "saves" / scenario["save"], self.save)
        self.log = self.out / "game.log"
        self.trace = (self.out / "state.jsonl").open("w")
        self.game = None
        self.token = self.out / "costs.token"
        self.key = None
        self.read_to = 0

    def start(self):
        with socket.socket() as other:
            if other.connect_ex(("127.0.0.1", PORT)) == 0:
                raise Failed(f"port {PORT} is taken: another game is served there")
        env = dict(os.environ)
        env.update(
            RENTEARTH_COSTS=str(PORT),
            RENTEARTH_COSTS_LOG=str(self.out / "costs.jsonl"),
            RENTEARTH_BACKGROUND="1",
            # Drawn offscreen, so the film is the game's with the screen
            # asleep, locked or covered.
            RENTEARTH_CANVAS="window",
        )
        if self.film:
            env["RENTEARTH_RECORD"] = str(self.film)
        env.update({k: str(v) for k, v in self.machine.get("env", {}).items()})
        env.update({k: str(v) for k, v in self.scenario.get("env", {}).items()})
        for name in OWN:
            env.pop(name, None)
        env.update(
            RENTEARTH_SAVE=str(self.save),
            RENTEARTH_SETTINGS=str(self.out / "settings.json"),
            RENTEARTH_UI_STATE=str(self.out / "windows.json"),
        )
        with self.log.open("w") as log:
            self.game = subprocess.Popen([str(BIN)], env=env, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)

    def ask(self, route, timeout=5):
        if not self.key:
            line = self.token.read_text()
            if not line.endswith("\n"):
                raise ConnectionError("the token is half written")
            name, _, value = line.strip().partition(": ")
            self.key = {name: value}
            self.token.unlink()
        asked = urllib.request.Request(
            f"http://127.0.0.1:{PORT}{route}", headers=self.key, method="GET" if route == "/state" else "POST"
        )
        with WEB.open(asked, timeout=timeout) as said:
            return json.loads(said.read() or b"null")

    def mark(self, said):
        self.marks.append((time.time(), said))

    def stop(self):
        if self.film and self.game and self.game.poll() is None:
            try:
                self.ask("/record/end", timeout=60)
            except OSError:
                pass
        if self.game and self.game.poll() is None:
            self.game.send_signal(signal.SIGTERM)
            try:
                self.game.wait(10)
            except subprocess.TimeoutExpired:
                self.game.kill()
        self.token.unlink(missing_ok=True)
        self.trace.close()

    def check_budget(self):
        costs = self.out / "costs.jsonl"
        if not costs.exists():
            return
        rows = [json.loads(line) for line in costs.read_text().splitlines() if line.strip()]
        own = self.scenario.get("budget", {})
        budget = own.get("frame_ms", self.machine.get("budget_ms"))
        medians = sorted(row["frame_ms"][0] for row in rows if row.get("frames"))
        if budget is not None and medians and (median := medians[len(medians) // 2]) > budget:
            raise Failed(f"median frame {median:.1f} ms, past the budget's {budget} ms")
        drawn = [
            row["ground"]["triangles"] + row["ground"]["card_triangles"]
            for row in rows
            if row.get("ground") and row.get("screen") == "Playing"
        ]
        if drawn:
            self.mark(f"ground: at most {max(drawn):,} triangles")
        if "triangles" in own and drawn and max(drawn) > own["triangles"]:
            raise Failed(f"the ground drew {max(drawn):,} triangles, past the budget's {own['triangles']:,}")

    def check_log(self):
        text = self.log.read_text(errors="replace")
        fresh, self.read_to = text[self.read_to :], len(text)
        for line in fresh.splitlines():
            if "panicked" in line or " ERROR " in line or " WARN " in line:
                self.mark(line.strip())
            if "panicked" in line or " ERROR " in line:
                raise Failed(f"log: {line.strip()}")
        if self.game.poll() is not None:
            raise Failed(f"game exited with {self.game.returncode}")

    def state(self):
        self.check_log()
        try:
            state = self.ask("/state")
        except urllib.error.HTTPError as why:
            why.close()
            raise Failed(f"/state: {why}") from None
        except (OSError, json.JSONDecodeError):
            return None
        if isinstance(state, dict):
            self.trace.write(json.dumps({"t": round(time.time(), 3), **state}) + "\n")
        return state

    def tell(self, route):
        """Asks for something to be done, failing if the game did not take it."""
        try:
            said = self.ask(route)
        except (OSError, json.JSONDecodeError) as why:
            self.check_log()
            raise Failed(f"{route}: {why}") from None
        if isinstance(said, dict) and said.get("ok") is False:
            raise Failed(f"{route}: {said.get('error', 'refused')}")

    def wait_until(self, conditions, within, again=None):
        within *= self.scale
        end = time.monotonic() + within
        due = time.monotonic() + RETRY
        while time.monotonic() < end:
            state = self.state()
            if state and all_hold(state, conditions):
                return state
            if again and time.monotonic() >= due:
                due += RETRY
                again()
            time.sleep(POLL)
        raise Failed(f"not {conditions} within {within} s; last {self.state()}")

    def step(self, n, step):
        said = step.get("say") or ", ".join(f"{k}={v}" for k, v in step.items())
        print(f"  {n:2d} {said}", flush=True)
        self.mark(f"{n}. {said}")
        for key in listed(step.get("release", [])):
            self.tell(f"/release?key={key}" if key != "all" else "/release")
        if "weather" in step:
            self.tell(f"/weather?name={step['weather']}")
        for route in listed(step.get("ask", [])):
            self.tell(route)
        click = None
        if "click" in step:
            click = lambda: self.tell(f"/click?text={urllib.parse.quote(step['click'])}")
            click()
        if "click_near" in step:
            self.tell(f"/click?near={urllib.parse.quote(step['click_near'])}")
        for key in listed(step.get("hold", [])):
            self.tell(f"/hold?key={key}")
        for key in listed(step.get("press", [])):
            self.tell(f"/press?key={key}")
        if "move" in step:
            x, y = step["move"]
            self.tell(f"/move?x={x}&y={y}")
        if "for" in step:
            end = time.monotonic() + step["for"]
            again = step.get("every")
            due = time.monotonic() + (again or 0)
            while time.monotonic() < end:
                self.state()
                if again and time.monotonic() >= due:
                    due += again
                    for key in listed(step.get("press", [])):
                        self.tell(f"/press?key={key}")
                    for route in listed(step.get("ask", [])):
                        self.tell(route)
                time.sleep(POLL)
        if "until" in step:
            self.wait_until(step["until"], step.get("within", 60), click)
            if "hold" in step and step.get("let_go", True):
                for key in listed(step["hold"]):
                    self.tell(f"/release?key={key}")
        if "expect" in step:
            time.sleep(POLL * 2)
            state = self.state()
            if not (state and all_hold(state, step["expect"])):
                raise Failed(f"expected {step['expect']}; got {state}")
        if "shot" in step:
            self.tell(f"/shot?name={urllib.parse.quote(step['shot'], safe='')}")

    def play(self):
        try:
            self.start()
            self.wait_until(self.scenario.get("ready", "state.ready"), self.scenario.get("load", 300))
            for n, step in enumerate(self.scenario["step"], 1):
                self.step(n, step)
            time.sleep(1)
            self.check_log()
            self.check_budget()
        except Failed as failure:
            self.mark(f"FAILED: {failure}")
            raise Failed(f"{failure}{self.at(self.marks[-1][0])}") from None
        finally:
            self.stop()
            self.caption()
            if self.scenario.get("profile"):
                hitches(self.out)


    def began(self):
        said = self.out / "play.json"
        return json.loads(said.read_text())["began"] if said.exists() else None

    def at(self, when):
        began = self.began()
        return f" (at {clock(when - began)} in {self.film})" if began and self.film else ""

    def caption(self):
        """The timeline beside the film, and its steps as the film's captions."""
        began = self.began() or (self.marks[0][0] if self.marks else time.time())
        marks = [(max(when - began, 0), said) for when, said in self.marks]
        (self.out / "timeline.txt").write_text("".join(f"{clock(t)}  {said}\n" for t, said in marks))
        if not (self.film and self.film.exists() and marks):
            return
        srt = self.out / "play.srt"
        ends = [t for t, _ in marks[1:]] + [marks[-1][0] + 5]
        srt.write_text(
            "".join(
                f"{n}\n{stamp(t)} --> {stamp(max(end, t + 1))}\n{said}\n\n"
                for n, ((t, said), end) in enumerate(zip(marks, ends), 1)
            )
        )
        captioned = self.out / "play.captioned.mp4"
        made = subprocess.run(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", str(self.film), "-i", str(srt),
             "-map", "0", "-map", "1", "-c", "copy", "-c:s", "mov_text", str(captioned)],
        )
        if made.returncode == 0:
            captioned.replace(self.film)


def clock(seconds):
    return f"{int(seconds // 60):02d}:{seconds % 60:04.1f}"


def stamp(seconds):
    ms = int(seconds * 1000)
    return f"{ms // 3600000:02d}:{ms // 60000 % 60:02d}:{ms // 1000 % 60:02d},{ms % 1000:03d}"


def prune():
    """Runs past a week old, and all but each scenario's last few."""
    if not OUT.exists():
        return
    old = time.time() - KEEP_DAYS * 86400
    for scenario in OUT.iterdir():
        if not scenario.is_dir() or scenario.is_symlink():
            continue
        if (scenario / "game.log").exists():
            shutil.rmtree(scenario, ignore_errors=True)
            continue
        runs = sorted(r for r in scenario.iterdir() if r.is_dir() and not r.is_symlink())
        for n, run in enumerate(reversed(runs)):
            if n >= KEEP_RUNS or run.stat().st_mtime < old:
                shutil.rmtree(run, ignore_errors=True)
        if not any(r for r in scenario.iterdir() if not r.is_symlink()):
            shutil.rmtree(scenario, ignore_errors=True)


def hitches(out):
    """The slow frames of a run, by the systems that led them."""
    log = out / "costs.hitches.jsonl"
    rows = [json.loads(line) for line in log.read_text().splitlines() if line.strip()] if log.exists() else []
    costs = out / "costs.jsonl"
    lines = costs.read_text().splitlines() if costs.exists() else []
    frames = sum(json.loads(line).get("frames", 0) for line in lines if line.strip())
    print(f"  {len(rows)} slow frames of about {frames}", end="")
    if not rows:
        print()
        return
    print(f", worst {max(r['main_ms'] for r in rows):.1f} ms of work")
    by = collections.defaultdict(lambda: [0, 0.0, 0.0])
    for row in rows:
        if not row["systems"]:
            continue
        system, ms = row["systems"][0]
        if "screenshot" in system:
            continue
        short = "::".join(system.split("<")[0].split("::")[-2:])
        by[short][0] += 1
        by[short][1] += ms
        by[short][2] = max(by[short][2], ms)
    for system, (count, total, worst) in sorted(by.items(), key=lambda kv: -kv[1][1])[:8]:
        print(f"  {count:4d} frames led by {system:48s} mean {total / count:6.1f} ms, worst {worst:6.1f}")


def listed(value):
    return [value] if isinstance(value, str) else list(value)


def machine(args):
    named = next((a.split("=", 1)[1] for a in args if a.startswith("--machine=")), None)
    named = named or os.environ.get("RENTEARTH_MACHINE")
    if not named:
        return {}
    path = HERE / "machines" / f"{named}.toml"
    if not path.exists():
        sys.exit(f"no machine named {named}")
    on = tomllib.loads(path.read_text())
    for key, value in on.items():
        if key not in MACHINE:
            sys.exit(f"{path.name}: no setting named {key}")
        if not isinstance(value, MACHINE[key]):
            sys.exit(f"{path.name}: {key} cannot be {value!r}")
    if own := [name for name in on.get("env", {}) if name in OWN]:
        sys.exit(f"{path.name}: {', '.join(own)} is the run's to set")
    return on


def main(args):
    build = "--no-build" not in args
    record = "--no-record" not in args and shutil.which("ffmpeg") is not None
    on = machine(args)
    names = [a for a in args if not a.startswith("--")] or on.get("scenarios", [])
    scenarios = sorted((HERE / "scenarios").glob("*.toml"))
    if names:
        missing = [n for n in names if not any(fnmatch.fnmatch(s.stem, n) for s in scenarios)]
        if missing:
            sys.exit(f"no scenario named {', '.join(missing)}")
        scenarios = [s for s in scenarios if any(fnmatch.fnmatch(s.stem, n) for n in names)]
    loaded = {path: tomllib.loads(path.read_text()) for path in scenarios}
    features = "drive,profile" if any(s.get("profile") for s in loaded.values()) else "drive"
    if build:
        subprocess.run(
            ["cargo", "build", "-p", "rentearth", "--bin", "rentearth", "--features", features],
            cwd=ROOT,
            check=True,
        )
    prune()
    failed = []
    for path in scenarios:
        print(f"{path.stem}:", flush=True)
        began = time.monotonic()
        try:
            Run(path.stem, loaded[path], on, record).play()
            print(f"{path.stem}: passed in {time.monotonic() - began:.0f} s")
        except Failed as failure:
            print(f"{path.stem}: FAILED: {failure}")
            failed.append(path.stem)
    if failed:
        sys.exit(f"failed: {', '.join(failed)} (see {OUT})")


if __name__ == "__main__":
    main(sys.argv[1:])
