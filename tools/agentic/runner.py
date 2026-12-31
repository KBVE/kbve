"""Takes one task at a time for this machine, works it through an engine and reports.

Tasks come from kbve-agent when KBVE_AGENT_URL is set, by this machine's key
(KBVE_MACHINE_KEY, or that line in .env.machine at the repo root), else from a
queue file under harness.logs() that keeps the service's rules: one holder, a
lease renewed each minute, a lapsed lease is lost and never taken again unless
requeued."""

import argparse
import datetime
import http.client
import json
import os
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import claims  # noqa: E402
import harness  # noqa: E402

LEASE_SECS = 600
CHECK_IN_SECS = 60
RETRY_SECS = 15
STATUS = Path(os.environ.get("ProgramFiles", "C:/Program Files"), "kbve/machine/status.json")
STATUS_SECS = 300
ENGINES = ("claude", "agy", "codex", "openrouter")
# The keys of a task's spec as agent.proto and the dashboard's queue form write them;
# "mr" is whether to open the pull request, and keeps its name on the wire.
SPEC = {"engine": str, "prompt": str, "check": str, "subject": str, "allow": list, "mr": bool}
DOWN = (urllib.error.URLError, TimeoutError, ValueError)
# A bad request or a revoked key: asking again gets the same answer.
REFUSED = (400, 401)


class Queue:
    """A JSON list of tasks: slug, spec, state, attempt, lease_until, summary."""

    def __init__(self, path):
        self.path = Path(path)

    def _edit(self, fn):
        with claims.guard(self.path.parent / f".{self.path.name}.d"):
            tasks = json.loads(self.path.read_text()) if self.path.exists() else []
            out = fn(tasks)
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(tasks, indent=1) + "\n")
            os.replace(tmp, self.path)
            return out

    def _lapse(self, tasks, now):
        for t in tasks:
            if t["state"] == "held" and t["lease_until"] < now:
                t["state"] = "lost"

    def add(self, slug, spec, now):
        def fn(tasks):
            if any(t["slug"] == slug and t["state"] in ("queued", "held") for t in tasks):
                return False
            tasks.append({"slug": slug, "spec": spec, "state": "queued", "attempt": 0,
                          "lease_until": None, "summary": None, "updated_at": now})
            return True
        return self._edit(fn)

    def take(self, now):
        def fn(tasks):
            self._lapse(tasks, now)
            for t in tasks:
                if t["state"] == "queued":
                    t.update(state="held", attempt=t["attempt"] + 1,
                             lease_until=now + LEASE_SECS, updated_at=now)
                    return {"slug": t["slug"], "spec": t["spec"], "attempt": t["attempt"]}
            return None
        return self._edit(fn)

    def _held(self, tasks, lease, now):
        self._lapse(tasks, now)
        return next((t for t in tasks if t["slug"] == lease["slug"] and t["state"] == "held"
                     and t["attempt"] == lease["attempt"]), None)

    def check_in(self, lease, now):
        def fn(tasks):
            t = self._held(tasks, lease, now)
            if t:
                t["lease_until"] = now + LEASE_SECS
            return t is not None
        return self._edit(fn)

    def finish(self, lease, ok, summary, now):
        def fn(tasks):
            t = self._held(tasks, lease, now)
            if t:
                t.update(state="done" if ok else "failed", summary=summary,
                         lease_until=None, updated_at=now)
            return t is not None
        return self._edit(fn)

    def report(self, status):
        """A local queue has no board to tell."""

    def requeue(self, slug, now):
        def fn(tasks):
            if any(t["slug"] == slug and t["state"] in ("queued", "held") for t in tasks):
                return False
            for t in reversed(tasks):
                if t["slug"] == slug and t["state"] in ("lost", "failed"):
                    t.update(state="queued", updated_at=now)
                    return True
            return False
        return self._edit(fn)

    def list(self):
        return self._edit(lambda tasks: [dict(t) for t in tasks])


class NoRedirect(urllib.request.HTTPRedirectHandler):
    """urllib would send the key on to wherever a redirect points."""

    def redirect_request(self, *a, **kw):
        return None


class Service:
    """kbve-agent's machine routes, which know the machine by its key."""

    def __init__(self, url, key, opener=None, sleep=time.sleep, tick=time.monotonic):
        at = urllib.parse.urlsplit(url)
        if at.scheme != "https" and not (at.scheme == "http" and at.hostname in ("127.0.0.1", "localhost", "::1")):
            raise ValueError(f"KBVE_AGENT_URL {url}: a machine key is sent over https only")
        self.url = url.rstrip("/")
        self.key = key
        self.opener = opener or urllib.request.build_opener(NoRedirect).open
        self.sleep = sleep
        self.tick = tick

    def _post(self, route, body):
        req = urllib.request.Request(
            f"{self.url}/v1/machine/{route}",
            data=json.dumps(body).encode(),
            headers={"Authorization": f"Bearer {self.key}", "Content-Type": "application/json"},
            method="POST",
        )
        try:
            with self.opener(req, timeout=30) as res:
                return json.loads(res.read() or b"{}")
        except (http.client.HTTPException, ConnectionError) as e:
            raise urllib.error.URLError(e) from e

    def take(self, now):
        out = self._post("take", {})
        lease = out.get("lease")
        if not lease:
            return None
        # Counted on this machine's clock, which need not agree with the service's.
        return {"slug": out["slug"], "spec": out["spec"], "attempt": lease["attempt"], "task": lease["task"],
                "until": now + LEASE_SECS}

    @staticmethod
    def _lease(lease):
        return {"task": lease["task"], "attempt": lease["attempt"]}

    def report(self, status):
        """Tells the board why the machine holds no task; a miss is retried next tick."""
        try:
            self._post("report", {"status": status[:4000]})
        except DOWN:
            pass

    def check_in(self, lease, now):
        try:
            body = {"lease": self._lease(lease), "seen": lease.get("seen", 0), "status": f"running {lease['slug']}"}
            out = self._post("check-in", body)
        except DOWN as e:
            print(f"{lease['slug']}: check-in: {e}", file=sys.stderr)
            return getattr(e, "code", None) not in REFUSED and now < lease["until"]
        if out.get("held"):
            lease["until"] = now + LEASE_SECS
        for m in out.get("messages") or []:
            lease["seen"] = max(lease.get("seen", 0), m["id"])
            print(f"{lease['slug']}: {m['sender']}: {m['body']}", file=sys.stderr)
        return bool(out.get("held"))

    def finish(self, lease, ok, summary, now):
        """Sends the result, again and again while the lease could still stand."""
        body = {"lease": self._lease(lease), "done": ok, "summary": summary[:4000]}
        start = self.tick()
        while True:
            try:
                return bool(self._post("finish", body).get("accepted"))
            except DOWN as e:
                print(f"{lease['slug']}: finish: {e}", file=sys.stderr)
                if getattr(e, "code", None) in REFUSED or now + self.tick() - start >= lease["until"]:
                    return False
            self.sleep(RETRY_SECS)


def machine_env(top, name):
    """`name` from the environment, else from the gitignored .env.machine."""
    return os.environ.get(name) or harness.env_file(top / ".env.machine", name)


def source(top, queue_path=None):
    url = machine_env(top, "KBVE_AGENT_URL")
    if url and not queue_path:
        key = machine_env(top, "KBVE_MACHINE_KEY")
        if not key:
            sys.exit("KBVE_AGENT_URL is set but no KBVE_MACHINE_KEY: add it to .env.machine")
        try:
            return Service(url, key)
        except ValueError as e:
            sys.exit(str(e))
    return Queue(queue_path or default_queue())


def default_queue():
    # Beside the harness's task states, never among them: it reads every *.json there.
    d = harness.logs() / "runner"
    d.mkdir(exist_ok=True)
    return d / "queue.json"


def spec_of(text):
    """A task's spec: engine, prompt, and optional check, subject, allow and mr (open the PR, default true)."""
    spec = json.loads(text) if isinstance(text, str) else text
    if not isinstance(spec, dict):
        raise ValueError("a spec is a JSON object")
    for k, v in spec.items():
        if k not in SPEC:
            raise ValueError(f"unknown field {k!r}")
        if not isinstance(v, SPEC[k]) or (k == "allow" and not all(isinstance(a, str) for a in v)):
            raise ValueError(f"wrong type for {k!r}")
    if spec.get("engine", "claude") not in ENGINES:
        raise ValueError(f"unknown engine {spec.get('engine')!r}")
    if not spec.get("prompt"):
        raise ValueError("a task needs a prompt")
    return spec


def windows_busy(path, now):
    """The kbve-machine watchdog's reasons; without a fresh answer the machine counts as busy."""
    try:
        s = json.loads(Path(path).read_text(encoding="utf-8"))
        age = now - datetime.datetime.fromisoformat(s["checked_at"]).timestamp()
        why = [*s["busy"], *(p for p in s["problems"] if p in ("disk-low", "viewers-unknown"))]
    except (OSError, ValueError, KeyError, TypeError) as e:
        return [f"no machine status, is tools/windows/machine installed? ({type(e).__name__})"]
    return why if age < STATUS_SECS else [f"machine status is {int(age)}s old"]


def stop(child):
    """Ends the engine; on Windows its children too, which would outlive it."""
    if sys.platform == "win32":
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(child.pid)],
                       capture_output=True, check=False)
    else:
        child.terminate()


def busy_here(top):
    """This machine's reasons to take nothing now, from its platform's module."""
    if sys.platform == "darwin":
        import mac

        return mac.busy(top)
    if sys.platform == "win32":
        return windows_busy(STATUS, time.time())
    return []


def commands(top, slug, spec):
    """The engine's run, wrapped so a Mac's worker yields to CI, then its pull request."""
    engine = spec.get("engine", "claude")
    tool = [(top / "tools" / engine / f"{engine}.py").as_posix()]
    if sys.platform == "win32":
        # No shebang there.
        tool = ["uv", "run", "--quiet", "--script", *tool]
    run = [*tool, "run", slug, spec["prompt"]]
    for flag in ("check", "subject"):
        if spec.get(flag):
            run += [f"--{flag}", spec[flag]]
    for allow in spec.get("allow", []):
        run += ["--allow", allow]
    if sys.platform == "darwin":
        run = [sys.executable, str(HERE / "mac.py"), "yield", "--", *run]
    return run, [*tool, "pr", slug]


def work(source, lease, top, spawn=subprocess.Popen, clock=time.time, every=CHECK_IN_SECS):
    """Runs one leased task; the child is stopped if the lease is lost."""
    slug = lease["slug"]
    try:
        spec = spec_of(lease["spec"])
    except ValueError as e:
        source.finish(lease, False, f"bad spec: {e}", clock())
        return False
    run, pr = commands(top, slug, spec)
    child = spawn(run, cwd=top)
    lost = threading.Event()

    def renew():
        held = True
        try:
            while held and child.poll() is None:
                held = False
                held = source.check_in(lease, clock())
                if held:
                    time.sleep(every)
        finally:
            # Also when a check-in raised: no engine runs on without a lease.
            if not held:
                lost.set()
                stop(child)

    keeper = threading.Thread(target=renew, daemon=True)
    keeper.start()
    code = child.wait()
    keeper.join(timeout=every + 5)
    if lost.is_set():
        print(f"{slug}: lease lost, stopped", file=sys.stderr)
        return False
    wants_pr = spec.get("mr", True)
    ok = code == 0 and (not wants_pr or spawn(pr, cwd=top).wait() == 0)
    summary = ("pr opened" if wants_pr else "run ok, no pr asked") if ok else (
        f"run exited {code}" if code else "pr refused")
    return source.finish(lease, ok, summary, clock()) and ok


def once(source, top, clock=time.time, busy=busy_here, **kw):
    """Takes and works one task; None when there was nothing to do."""
    why = busy(top)
    if why:
        status = "busy: " + "; ".join(why)
        print(status, file=sys.stderr)
        source.report(status)
        return None
    lease = source.take(clock())
    if lease is None:
        source.report("idle")
        return None
    print(f"took {lease['slug']} (attempt {lease['attempt']})", file=sys.stderr)
    return work(source, lease, top, clock=clock, **kw)


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("--queue", help="default: <agentic state>/runner/queue.json")
    sub = p.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("add")
    a.add_argument("slug")
    a.add_argument("prompt")
    a.add_argument("--engine", default="claude", choices=ENGINES)
    a.add_argument("--check")
    a.add_argument("--subject")
    a.add_argument("--allow", action="append", default=[])
    a.add_argument("--no-pr", "--no-mr", dest="mr", action="store_false", help="a trial: run and check only")
    sub.add_parser("once")
    lp = sub.add_parser("loop")
    lp.add_argument("--every", type=int, default=300, help="seconds between looks when idle")
    sub.add_parser("list")
    rq = sub.add_parser("requeue")
    rq.add_argument("slug")
    args = p.parse_args(argv)
    if sys.platform == "win32":
        # A Windows worker runs on its Claude Code sign-in, though its .env may hold an API key.
        os.environ.setdefault("CLAUDE_AUTH", "login")
        os.environ.setdefault("KBVE_AGENT_ROLE", "worker")

    top = harness.root()
    queue = Queue(args.queue or default_queue())
    work_from = source(top, args.queue)
    now = time.time()
    if args.cmd == "add":
        spec = {k: v for k in ("engine", "prompt", "check", "subject", "allow")
                if (v := getattr(args, k))}
        if not args.mr:
            spec["mr"] = False
        if not queue.add(args.slug, json.dumps(spec), now):
            sys.exit(f"{args.slug} is already queued or held")
        return 0
    if args.cmd == "list":
        for t in queue.list():
            print(f"{t['slug']}\t{t['state']}\tattempt {t['attempt']}\t{t['summary'] or ''}")
        return 0
    if args.cmd == "requeue":
        return 0 if queue.requeue(args.slug, now) else 1
    if args.cmd == "once":
        done = once(work_from, top)
        return 0 if done in (None, True) else 1
    loop(top, args.queue, args.every)


def loop(top, queue_path, every, sleep=time.sleep):
    """Reads .env.machine again each pass, so a key put there is used without a restart."""
    while True:
        try:
            idle = once(source(top, queue_path), top) is None
        except DOWN as e:
            print(f"service unreachable: {e}", file=sys.stderr)
            idle = True
        if idle:
            sleep(every)


if __name__ == "__main__":
    sys.exit(main())
