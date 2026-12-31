"""Step six: a hosted War Sim match. `net::playbot::host_war` is `net::host`'s
server app behind a UDP port; two headless commanders and a third link dial it."""

import json
import math
import os
import queue
import subprocess
import sys
import threading
import time

from play_common import RESULTS, note
from rig import ROOT, SCRATCH, UDP, Bot, bot_binary

STEP = "6 war"
ADDR = f"127.0.0.1:{UDP + 20}"
LIMIT = float(os.environ.get("WAR_LIMIT", 900))


class Host:
    def __init__(self):
        os.makedirs(SCRATCH, exist_ok=True)
        self.soldiers = []
        self.at = 0
        self.lines = queue.Queue()
        self.log = open(os.path.join(SCRATCH, "war-host.log"), "ab")
        self.proc = subprocess.Popen(
            [bot_binary(), "--ignored", "--exact", "--nocapture", "net::playbot::host_war"],
            env={**os.environ, "PLAYBOT_ADDR": ADDR, "RUST_LOG": "info,rareicon_server=info", "RUST_BACKTRACE": "1", "NO_COLOR": "1"},
            cwd=os.path.join(ROOT, "apps/rareicon/game"),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        threading.Thread(target=self.pump, daemon=True).start()

    def pump(self):
        for line in self.proc.stdout:
            if line.startswith("EVT soldiers "):
                self.soldiers = json.loads(line.split(" ", 2)[2])
                self.at = time.time()
                continue
            self.log.write(line.encode())
            self.log.flush()
            if line.startswith("EVT hosting"):
                self.lines.put(line)

    def fresh(self, secs=8):
        then = self.at
        end = time.time() + secs
        while self.at == then and time.time() < end:
            time.sleep(0.1)
        return self.soldiers

    def alive(self):
        return self.proc.poll() is None


def side(rows, which):
    return [row for row in rows if row[0] == which]


def middle(rows):
    return [sum(row[2] for row in rows) / len(rows), sum(row[3] for row in rows) / len(rows)]


def up(rows):
    return len([row for row in rows if row[4] > 0])


def tally(bot):
    return bot.state()["tally"]


def main():
    host = Host()
    host.lines.get(timeout=120)
    time.sleep(1)
    one = Bot(name="war-one", addr=ADDR, door=False, env={"PLAYBOT_ID": "101", "PLAYBOT_TIMEOUT": "600"})
    print(one.joined(120), flush=True)
    one.settled(60)
    two = Bot(name="war-two", addr=ADDR, door=False, env={"PLAYBOT_ID": "102", "PLAYBOT_TIMEOUT": "600"})
    print(two.joined(120), flush=True)
    two.settled(60)
    third = Bot(name="war-three", addr=ADDR, door=False, env={"PLAYBOT_ID": "103", "PLAYBOT_TIMEOUT": "600"})
    third.joined(120)
    third.settled(60)
    time.sleep(4)
    rows = host.fresh()
    t1, t2 = tally(one), tally(two)
    note(STEP, "two sides, one to each commander", t1 and t2 and t1["side"] != t2["side"] and len(rows) > 0, (t1, t2, "soldiers", len(rows), "third", tally(third)))
    a, b = side(rows, 0), side(rows, 1)
    print("armies", len(a), middle(a), len(b), middle(b), flush=True)
    field = one.ask("war")["field"]

    # Own march, then a foreign one, each over a real link.
    side0_id = t1["side"]
    mine, theirs = (one, two) if side0_id == 0 else (two, one)
    to = [field[0] - 200, field[1] + 320]
    mine.send("March", {"squads": [0], "to": to})
    time.sleep(14)
    rows = host.fresh()
    squad = [row for row in rows if row[0] == 0 and row[1] == 0]
    near = [row for row in squad if math.dist(row[2:4], to) < 160]
    note(STEP, "a March moves its own squad", len(near) > 0, (len(near), len(squad), middle(squad), to))

    before = {tuple(row[:2]): middle([r for r in rows if r[:2] == row[:2]]) for row in side(rows, 1)}
    foreign = [field[0] + 900, field[1] - 300]
    third.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": foreign})
    behind = [field[0] - 900, field[1] + 200]
    mine.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": behind})
    time.sleep(10)
    rows = host.fresh()
    after = {tuple(row[:2]): middle([r for r in rows if r[:2] == row[:2]]) for row in side(rows, 1)}
    moved = {key: round(math.dist(before[key], after[key])) for key in before if key in after}
    note(STEP, "a March by a link that leads nothing, and one by the enemy, leave side 1 standing", max(moved.values()) < 40, moved)
    bad = [row for row in side(rows, 0) if False]
    # Bring ours back so a fight can be had.
    mine.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": [field[0], field[1]]})

    # A view past the body.
    body_before = one.state()["body"]["at"]
    far = [field[0] + 3000, field[1]]
    seen = len([row for row in one.near() if row["side"] is not None])
    one.send("ViewAt", {"at": far})
    time.sleep(6)
    state = one.state()
    later = len([row for row in one.near() if row["side"] is not None])
    note(STEP, "panning keeps the body", state["body"] and state["body"]["at"] is not None, (body_before, state["body"] and state["body"]["at"]))
    note(STEP, "panning away sends the army out of sight", later < seen, (seen, later))
    one.send("ViewAt", {"at": field})
    time.sleep(4)
    back = len([row for row in one.near() if row["side"] is not None])
    note(STEP, "panning back brings it into sight", back > later, (later, back))

    # Everybody looks away; both sides are sent at each other.
    for bot in (one, two):
        bot.send("ViewAt", {"at": far})
    for bot in (mine, theirs):
        bot.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": field})
    t0 = time.time()
    first = None
    fought = None
    ended = None
    last = 0
    while time.time() - t0 < LIMIT and host.alive():
        rows = host.fresh(4)
        now = time.time() - t0
        t = tally(one)
        if first is None and rows:
            first = sum(row[4] for row in rows)
        total = sum(row[4] for row in rows)
        if fought is None and total < first:
            fought = now
            note(STEP, "soldiers fight with no view on them", True, (round(now), first, total, t))
        if now - last > 20:
            last = now
            print(round(now), "tally", t, "up", up(side(rows, 0)), up(side(rows, 1)), "middles", side(rows, 0) and [round(v) for v in middle(side(rows, 0))], side(rows, 1) and [round(v) for v in middle(side(rows, 1))], flush=True)
            # A commander re-sends at the enemy, as a player would.
            s0, s1 = side(rows, 0), side(rows, 1)
            alive0 = [row for row in s0 if row[4] > 0]
            alive1 = [row for row in s1 if row[4] > 0]
            if alive0 and alive1:
                mine.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": middle(alive1)})
                theirs.send("March", {"squads": [0, 1, 2, 3, 4, 5], "to": middle(alive0)})
        if t and t.get("won") is not None:
            ended = (round(now), t, tally(two))
            break
    note(STEP, "host survived the match", host.alive(), "")
    if fought is None:
        note(STEP, "soldiers fight with no view on them", False, "no health lost")
    note(STEP, "the match reaches an end", ended is not None, ended or (tally(one), up(side(host.soldiers, 0)), up(side(host.soldiers, 1))))
    if ended:
        time.sleep(8)
        note(STEP, "tallies agree at the end", (tally(one) or {}).get("won") != (tally(two) or {}).get("won"), (tally(one), tally(two)))
    for bot in (one, two, third):
        bot.quit()
    time.sleep(2)
    host.proc.terminate()
    print(json.dumps(RESULTS, indent=0))


if __name__ == "__main__":
    main()
