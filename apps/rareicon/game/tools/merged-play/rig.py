"""What the merged-play script stands on: the real server process, a headless
player (`net::playbot`) on a pipe, and the save between runs."""

import glob
import json
import os
import queue
import re
import signal
import sqlite3
import subprocess
import threading
import time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../../../.."))
SCRATCH = os.environ.get("PLAY_TMP", "/tmp/rareicon-merged-play")
UDP, WS, HTTP = (int(os.environ.get("PLAY_PORT", 5210)) + n for n in (0, 1, 2))
SAVE = os.path.join(SCRATCH, "world.sqlite")
SECRET = "ab" * 32

ITEMS = {}
for line in open(os.path.join(ROOT, "crates/kbve-registry/src/item.rs")):
    found = re.match(r"pub const (\w+): ItemKey = ItemKey\((\d+)\);", line)
    if found:
        ITEMS[found[1]] = int(found[2])


def bot_binary():
    if os.environ.get("PLAYBOT_BIN"):
        return os.environ["PLAYBOT_BIN"]
    runs = glob.glob(os.path.join(ROOT, "target/debug/deps/rareicon-*"))
    runs = [path for path in runs if os.access(path, os.X_OK) and "." not in os.path.basename(path)]
    return max(runs, key=os.path.getmtime)


class Server:
    def __init__(self, log="server", fresh=False, env=None):
        os.makedirs(SCRATCH, exist_ok=True)
        if fresh:
            for tail in ("", "-wal", "-shm"):
                if os.path.exists(SAVE + tail):
                    os.remove(SAVE + tail)
        self.path = os.path.join(SCRATCH, log + ".log")
        self.log = open(self.path, "ab")
        self.env = {
            **os.environ,
            "RAREICON_DEV": "true",
            "RAREICON_ALLOWED_ORIGINS": f"http://localhost:{HTTP + 10}",
            "RAREICON_SAVE_PATH": SAVE,
            "RAREICON_UDP_PORT": str(UDP),
            "RAREICON_WS_PORT": str(WS),
            "RAREICON_HTTP_PORT": str(HTTP),
            "RAREICON_PUBLIC_ADDRS": f"127.0.0.1:{UDP}",
            "RUST_LOG": "info,rareicon_server=debug",
            "RUST_BACKTRACE": "1",
            "NO_COLOR": "1",
            **(env or {}),
        }
        self.start()

    def start(self):
        self.mark = os.path.getsize(self.path)
        self.proc = subprocess.Popen(
            [os.path.join(ROOT, "target/debug/rareicon-server")],
            env=self.env,
            stdout=self.log,
            stderr=subprocess.STDOUT,
        )
        self.wait_for("reopened", 120)

    def text(self):
        with open(self.path, "rb") as held:
            held.seek(self.mark)
            return held.read().decode("utf8", "replace")

    def wait_for(self, pattern, secs):
        end = time.time() + secs
        while time.time() < end:
            if re.search(pattern, self.text()):
                return True
            if self.proc.poll() is not None:
                raise RuntimeError(f"server died ({self.proc.returncode}):\n{self.text()[-3000:]}")
            time.sleep(0.2)
        raise TimeoutError(pattern)

    def alive(self):
        return self.proc.poll() is None

    def kill9(self):
        self.proc.send_signal(signal.SIGKILL)
        self.proc.wait()

    def stop(self):
        self.proc.send_signal(signal.SIGTERM)
        try:
            self.proc.wait(20)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()

    def restart(self, how="kill9"):
        getattr(self, how)()
        self.start()


class Bot:
    def __init__(self, name="bot", secret=SECRET, addr=None, door=True, env=None):
        self.events = queue.Queue()
        self.kept = []
        self.log = open(os.path.join(SCRATCH, name + ".log"), "ab")
        run_env = {
            **os.environ,
            "PLAYBOT_ADDR": addr or f"127.0.0.1:{UDP}",
            "RUST_LOG": "warn",
            "RUST_BACKTRACE": "1",
            **(env or {}),
        }
        if door:
            run_env["PLAYBOT_DOOR"] = f"http://127.0.0.1:{HTTP}/token"
            run_env["PLAYBOT_SECRET"] = secret
        self.proc = subprocess.Popen(
            [bot_binary(), "--ignored", "--exact", "--nocapture", "net::playbot::play"],
            env=run_env,
            cwd=os.path.join(ROOT, "apps/rareicon/game"),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        threading.Thread(target=self.pump, daemon=True).start()

    def pump(self):
        for line in self.proc.stdout:
            self.log.write(line.encode())
            self.log.flush()
            if line.startswith("EVT "):
                _, kind, body = line.rstrip("\n").split(" ", 2)
                self.events.put((kind, json.loads(body)))

    def line(self, text):
        self.proc.stdin.write(text + "\n")
        self.proc.stdin.flush()

    def await_event(self, kinds, secs=30, test=None):
        kinds = (kinds,) if isinstance(kinds, str) else kinds
        end = time.time() + secs
        while True:
            left = end - time.time()
            if left <= 0:
                raise TimeoutError(kinds)
            try:
                kind, body = self.events.get(timeout=left)
            except queue.Empty:
                raise TimeoutError(kinds) from None
            self.kept.append((kind, body))
            if kind in kinds and (test is None or test(body)):
                return kind, body

    def drain(self):
        while True:
            try:
                self.kept.append(self.events.get_nowait())
            except queue.Empty:
                return

    def since(self, mark=0):
        self.drain()
        return self.kept[mark:]

    def mark(self):
        self.drain()
        return len(self.kept)

    def msgs(self, mark, kind):
        return [body["v"] for what, body in self.since(mark) if what == "msg" and body["type"] == kind]

    def state(self):
        self.line("state")
        return self.await_event("state", 10)[1]

    def near(self):
        self.line("near")
        return self.await_event("near", 10)[1]

    def rows(self):
        self.line("rows")
        return self.await_event("rows", 10)[1]

    def ask(self, what):
        self.line("ask " + what)
        return self.await_event("ask", 120)[1]

    def send(self, kind, body):
        self.line(f"send {kind} {json.dumps(body)}")
        return self.await_event("sent", 10)[1]

    def goto(self, x, y, within=6, secs=40, run=False):
        self.line(f"goto {x} {y} {within} {secs}" + (" 1" if run else ""))
        kind, body = self.await_event(("arrived", "stuck"), secs + 5)
        return kind == "arrived", body

    def walk(self, x, y, within=6, secs=120):
        """Along a route of the walk rule's own tiles, keys held as a player's are."""
        at = self.state()["body"]["at"]
        way = self.ask(f"path {at[0]} {at[1]} {x} {y} {max(within, 26)}")
        if not way:
            return False, {"no route from": at}
        end = time.time() + secs
        for point in way[6::6] + [way[-1]]:
            ok, where = self.goto(point[0], point[1], within=10, secs=8, run=True)
            if time.time() > end:
                return False, where
        ok, where = self.goto(x, y, within=within, secs=6)
        return ok, where

    def joined(self, secs=60):
        return self.await_event("joined", secs)[1]

    def settled(self, secs=30):
        """Until this end holds its own body."""
        end = time.time() + secs
        while time.time() < end:
            state = self.state()
            if state["body"] and state["body"].get("at"):
                return state
            time.sleep(0.2)
        raise TimeoutError("no body")

    def quit(self):
        if self.proc.poll() is None:
            try:
                self.line("quit")
            except BrokenPipeError:
                pass
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def records(scope=None):
    db = sqlite3.connect(SAVE)
    try:
        query = "SELECT scope, key, version, body FROM record"
        if scope:
            return [
                (row[1], row[2], json.loads(row[3]))
                for row in db.execute(query + " WHERE scope = ?", (scope,))
            ]
        return list(db.execute(query))
    finally:
        db.close()


def rewrite(scope, key, version, body):
    db = sqlite3.connect(SAVE)
    try:
        db.execute(
            "INSERT OR REPLACE INTO record (scope, key, version, body, at) VALUES (?, ?, ?, ?, ?)",
            (scope, key, version, json.dumps(body).encode(), int(time.time() * 1000)),
        )
        db.commit()
    finally:
        db.close()


def thing(name, count=1):
    return {"item": {"Thing": ITEMS[name]}, "count": count}
