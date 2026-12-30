"""What a Mac must be, and must not be doing, for a runner on it to take or keep a task."""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import harness  # noqa: E402

# A Mac's disk is shared with its CI runner and its owner.
DISK_FLOOR_GB = 30
# kern.memorystatus_level: the share of memory macOS counts as available.
MEMORY_FLOOR = 25
# A runner idles with no process under it; GitHub's listener starts a Runner.Worker per job.
RUNNERS = ("Runner.Listener", "forgejo-runner")
TOOLS = ("git", "gh", "claude", "uv", "proto", "moon", "cargo", "pnpm")
SLEEP = re.compile(r"^\s*sleep\s+(\d+)", re.M)


def run(*cmd):
    try:
        out = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return out.stdout if out.returncode == 0 else None


def parse_ps(text):
    """`ps -axo pid=,ppid=,command=` as (pid, ppid, command) rows."""
    rows = []
    for line in text.splitlines():
        parts = line.split(None, 2)
        if len(parts) == 3 and parts[0].isdigit() and parts[1].isdigit():
            rows.append((int(parts[0]), int(parts[1]), parts[2]))
    return rows


def jobs(rows):
    """The CI runners that have a process under them: a runner idles with none."""
    children = {}
    for pid, ppid, _ in rows:
        children.setdefault(ppid, []).append(pid)
    busy = []
    for pid, _, command in rows:
        name = os.path.basename(command.split()[0])
        if name in RUNNERS and children.get(pid) and name not in busy:
            busy.append(name)
    return busy


def on_battery(text):
    return text is not None and "'Battery Power'" in text


def sleeps(text):
    """Whether the machine sleeps on its own: `pmset -g` sleep 0 is never."""
    m = SLEEP.search(text or "")
    return m is not None and int(m[1]) != 0


def reasons(running, free_gb, memory, battery):
    why = [f"{name} is running a job" for name in running]
    if free_gb is not None and free_gb < DISK_FLOOR_GB:
        why.append(f"{free_gb:.0f} GB disk free, under {DISK_FLOOR_GB}")
    if memory is not None and memory < MEMORY_FLOOR:
        why.append(f"{memory}% memory available, under {MEMORY_FLOOR}%")
    if battery:
        why.append("on battery")
    return why


def busy(path):
    """Why this Mac should take no task now; empty when it may."""
    rows = parse_ps(run("ps", "-axo", "pid=,ppid=,command=") or "")
    level = (run("sysctl", "-n", "kern.memorystatus_level") or "").strip()
    return reasons(
        jobs(rows),
        shutil.disk_usage(path).free / 1e9,
        int(level) if level.isdigit() else None,
        on_battery(run("pmset", "-g", "batt")),
    )


def tree(rows, root):
    """root and every process under it."""
    children = {}
    for pid, ppid, _ in rows:
        children.setdefault(ppid, []).append(pid)
    out, todo = set(), [root]
    while todo:
        pid = todo.pop()
        if pid not in out:
            out.add(pid)
            todo.extend(children.get(pid, []))
    return out


def background(pid, on):
    """macOS background priority, throttling CPU and disk; -B lifts it."""
    return run("taskpolicy", "-b" if on else "-B", "-p", str(pid)) is not None


def step(rows, root, held, apply=background):
    """One look: a worker's tree steps back while a CI job runs, and back up after."""
    live = tree(rows, root) if any(pid == root for pid, _, _ in rows) else set()
    if jobs(rows):
        return (held & live) | {pid for pid in live - held if apply(pid, True)}
    for pid in held & live:
        apply(pid, False)
    return set()


def yield_to_ci(root, alive, every=15):
    """Watches root's tree until alive() is false; returns nothing."""
    held = set()
    while alive():
        rows = parse_ps(run("ps", "-axo", "pid=,ppid=,command=") or "")
        was = bool(held)
        held = step(rows, root, held)
        if bool(held) != was:
            print("ci job running: worker in background" if held else "ci idle: worker back", file=sys.stderr)
        time.sleep(every)


def hook_installed(top):
    """Whether the pre-push git runs here is, or is husky's stub for, tools/hooks/pre-push."""
    # --git-path follows core.hooksPath and the shared git dir, so a hook git would not read is not found.
    found = harness.git("rev-parse", "--git-path", "hooks/pre-push", cwd=top, check=False)
    hook = top / found if found else None
    if hook is None or not hook.is_file():
        return False
    for path in (hook, hook.parent.parent / hook.name):
        # husky's stub in .husky/_ runs the script of the same name one level up.
        if path.is_file() and "tools/hooks/pre-push" in path.read_text(errors="replace"):
            return True
    return False


CHANNEL = re.compile(r'^\s*channel\s*=\s*"([^"]+)"', re.M)


def proto_status(text):
    """`proto status --json` past any NDJSON message lines before it."""
    start = (text or "").find("{\n")
    if start < 0:
        return {}
    try:
        return json.loads(text[start:])
    except ValueError:
        return {}


def missing_pins(status, channel, toolchains):
    """Pinned versions not installed: proto's, and the rust channel by rustup,
    which proto counts as missing when rustup installed it."""
    out = [f"{name} {t.get('config_version')}" for name, t in sorted(status.items())
           if name != "rust" and not t.get("is_installed")]
    if channel and not any(line.startswith(f"{channel}-") for line in (toolchains or "").splitlines()):
        out.append(f"rust {channel}")
    return out


def doctor(top):
    """(check, ok, detail) for what a worker on this Mac needs."""
    out = [(f"{t} on PATH", bool(shutil.which(t)), shutil.which(t) or "missing") for t in TOOLS]
    out.append(("sccache on PATH", bool(shutil.which("sccache")), "worktrees build without a shared cache"))
    pin = top / "rust-toolchain.toml"
    pinned = CHANNEL.search(pin.read_text()) if pin.exists() else None
    missing = missing_pins(
        proto_status(run("proto", "status", "--json")),
        pinned[1] if pinned else None,
        run("rustup", "toolchain", "list"),
    )
    out.append(("pinned toolchains", not missing, "missing " + ", ".join(missing) + ": proto install"))
    try:
        auth = json.loads(run("claude", "auth", "status") or "{}")
    except ValueError:
        auth = {}
    out.append(("claude signed in", auth.get("loggedIn") is True, "claude auth login: workers run as CLAUDE_AUTH=login"))
    out.append(("gh signed in", run("gh", "auth", "status") is not None, "gh auth login"))
    out.append(("pre-push hook", hook_installed(top), "moon run hooks:install"))
    out.append((
        ".env.worker token",
        harness.worker_token(top) is not None,
        "PRs open as the agent-worker bot, not the owner",
    ))
    out.append(("runner LaunchAgent", agent_loaded(), "moon run agentic:mac -- install"))
    out.append(queue_check(top))
    free = shutil.disk_usage(top).free / 1e9
    out.append(("disk", free >= DISK_FLOOR_GB, f"{free:.0f} GB free"))
    out.append(("never sleeps", not sleeps(run("pmset", "-g")), "sudo pmset -c sleep 0"))
    out.append(("on AC power", not on_battery(run("pmset", "-g", "batt")), "plug it in"))
    return out


LABEL = "com.kbve.agentic.runner"


def agent_loaded():
    return run("launchctl", "print", f"gui/{os.getuid()}/{LABEL}") is not None


def queue_check(top):
    """Whether the runner takes from kbve-agent, as runner.source decides."""
    import runner

    url, key = (runner.machine_env(top, n) for n in ("KBVE_AGENT_URL", "KBVE_MACHINE_KEY"))
    if url and key:
        return ("runner takes from kbve-agent", True, url)
    register = "the key /dashboard/agents/queue/ shows on adding this machine (any name, tags macos rust)"
    if url:
        return ("runner takes from kbve-agent", False, f"KBVE_MACHINE_KEY missing from .env.machine: {register}")
    return ("runner takes from kbve-agent", False,
            f"local queue file: put KBVE_AGENT_URL, the kbve-agent address, in .env.machine, and as KBVE_MACHINE_KEY {register}")


def agent_path():
    return Path.home() / "Library" / "LaunchAgents" / f"{LABEL}.plist"


def plist(top, logs, path_env):
    """A LaunchAgent running `runner.py loop` on the Claude Code sign-in, restarted when it ends."""
    return {
        "Label": LABEL,
        # By name on PATH: a brew upgrade removes the versioned interpreter.
        "ProgramArguments": ["/usr/bin/env", "python3", str(top / "tools" / "agentic" / "runner.py"), "loop"],
        "WorkingDirectory": str(top),
        "EnvironmentVariables": {"PATH": path_env, "CLAUDE_AUTH": "login", "KBVE_AGENT_ROLE": "worker"},
        "RunAtLoad": True,
        "KeepAlive": True,
        # A loop that dies at once is not restarted faster than this.
        "ThrottleInterval": 60,
        "ProcessType": "Background",
        "StandardOutPath": str(logs / "runner.out.log"),
        "StandardErrorPath": str(logs / "runner.err.log"),
    }


def launchd(action, top):
    import plistlib

    target = f"gui/{os.getuid()}"
    path = agent_path()
    if action == "status":
        out = run("launchctl", "print", f"{target}/{LABEL}")
        state = re.search(r"^\s*state = (.+)$", out or "", re.M)
        print(f"{LABEL}: {state[1] if state else 'not loaded'}; plist {'at ' + str(path) if path.exists() else 'absent'}")
        return 0 if state else 1
    run("launchctl", "bootout", f"{target}/{LABEL}")
    if action == "remove":
        path.unlink(missing_ok=True)
        return 0
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(plistlib.dumps(plist(top, harness.logs(), os.environ.get("PATH", ""))))
    return 0 if run("launchctl", "bootstrap", target, str(path)) is not None else 1


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("what", choices=["busy", "doctor", "yield", "install", "remove", "status"])
    p.add_argument("--json", action="store_true")
    p.add_argument("--pid", type=int, help="yield: a running worker to watch")
    p.add_argument("cmd", nargs=argparse.REMAINDER, help="yield: -- a command to run and watch")
    args = p.parse_args(argv)
    if args.what == "yield":
        cmd = args.cmd[1:] if args.cmd[:1] == ["--"] else args.cmd
        if bool(args.pid) == bool(cmd):
            p.error("yield takes --pid or -- <command>, one of them")
        if args.pid:
            yield_to_ci(args.pid, lambda: run("kill", "-0", str(args.pid)) is not None)
            return 0
        child = subprocess.Popen(cmd)
        watcher = threading.Thread(
            target=yield_to_ci, args=(child.pid, lambda: child.poll() is None), daemon=True
        )
        watcher.start()
        return child.wait()
    top = harness.root()
    if args.what in ("install", "remove", "status"):
        return launchd(args.what, top)
    if args.what == "busy":
        why = busy(top)
        print(json.dumps(why) if args.json else "\n".join(why) or "free")
        return 1 if why else 0
    checks = doctor(top)
    if args.json:
        print(json.dumps([{"check": c, "ok": ok, "detail": d} for c, ok, d in checks]))
    else:
        for c, ok, d in checks:
            print(f"{'ok  ' if ok else 'FAIL'} {c}" + ("" if ok else f": {d}"))
    return 0 if all(ok for _, ok, _ in checks) else 1


if __name__ == "__main__":
    sys.exit(main())
