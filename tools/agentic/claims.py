"""Who holds which worktree, path or named job on this machine.

A target with a slash (or `.`) is a path; anything else is a name."""

import argparse
import calendar
import contextlib
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

if os.name == "nt":
    import windows
else:
    import fcntl

HERE = Path(__file__).resolve().parent
# Seconds two readings of one process's start may differ by.
SLACK = 5
LSTART = "%a %b %d %H:%M:%S %Y"
LOCK_PID = re.compile(r"\(pid (\d+)(?: start ([^)]+))?\)")


def common_dir():
    out = subprocess.run(
        ["git", "rev-parse", "--path-format=absolute", "--git-common-dir"],
        cwd=HERE,
        check=True,
        capture_output=True,
        text=True,
    )
    return Path(out.stdout.strip())


def state_dir():
    state = os.environ.get("AGENTIC_STATE_DIR")
    return Path(state) if state else common_dir() / "agentic"


def epoch(lstart):
    try:
        return calendar.timegm(time.strptime(" ".join(lstart.split()), LSTART))
    except ValueError:
        return None


def proc_start(pid):
    # A slim image has /proc and no ps.
    fields = Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()
    boot = re.search(r"^btime (\d+)", Path("/proc/stat").read_text(), re.M)
    return fields[0], int(boot[1]) + int(fields[19]) // os.sysconf("SC_CLK_TCK")


def ps_start(pid):
    out = subprocess.run(
        ["ps", "-o", "stat=", "-o", "lstart=", "-p", str(pid)],
        env={**os.environ, "LC_ALL": "C", "TZ": "UTC"},
        check=False,
        capture_output=True,
        text=True,
        timeout=10,
    ).stdout
    stat, _, lstart = out.strip().partition(" ")
    return stat, epoch(lstart)


def started(pid):
    """Start epoch of a process; False once it is gone, None when unreadable."""
    if os.name == "nt":
        # Signal 0 is Ctrl-C there, so os.kill must not ask.
        return windows.started(pid)
    try:
        os.kill(pid, 0)
    except PermissionError:
        pass
    except (ProcessLookupError, OverflowError):
        return False
    try:
        stat, start = (proc_start if Path("/proc/stat").exists() else ps_start)(pid)
    except (OSError, ValueError, IndexError, TypeError, subprocess.SubprocessError):
        return None
    return False if stat.startswith("Z") else start


def live(pid, start, any_zone=False):
    if type(pid) is not int or pid <= 0:
        return False
    now = started(pid)
    if now is False:
        return False
    if now is None or start is None:
        return True
    off = abs(now - start)
    if any_zone and off <= 26 * 3600:
        off = min(off % 1800, -off % 1800)
    return off <= SLACK


def lock_live(reason):
    m = LOCK_PID.search(reason)
    if not m:
        # Locked by hand: it stands until someone unlocks it.
        return True
    # The start is in a zone the reason does not name (UTC today).
    return live(int(m[1]), epoch(m[2]) if m[2] else None, any_zone=True)


def worktrees(common):
    """(path, lock reason or None) of every linked worktree."""
    out = []
    for admin in sorted((Path(common) / "worktrees").glob("*")):
        try:
            tree = Path((admin / "gitdir").read_text().strip()).parent
        except (OSError, UnicodeDecodeError):
            continue
        try:
            reason = (admin / "locked").read_text(errors="replace").strip()
        except FileNotFoundError:
            reason = None
        except OSError:
            reason = "unreadable lock"
        out.append((os.path.realpath(admin / tree), reason))
    return out


def target_key(target):
    """The claim key of a target, and whether it is a path."""
    target = str(target)
    if os.sep in target or (os.altsep or os.sep) in target or target in (".", ".."):
        return os.path.realpath(target), True
    return target, False


def claim_file(directory, key):
    name = re.sub(r"[^\w-]+", "-", key)[-60:].strip("-")
    digest = hashlib.sha256(key.encode()).hexdigest()[:12]
    return Path(directory) / f"{name}-{digest}.json"


def read(path):
    """The claim in a file, or None when it is missing or not a claim."""
    try:
        c = json.loads(path.read_text())
    except (OSError, ValueError, RecursionError):
        return None
    if not isinstance(c, dict) or not isinstance(c.get("key"), str):
        return None
    if type(c.get("pid")) is not int or type(c.get("start")) is not int:
        return None
    return c


def claim_live(c):
    return c is not None and live(c["pid"], c["start"])


@contextlib.contextmanager
def guard(directory, waiting=lambda: None):
    """Holds the directory's lock; calls waiting() once if another process has it."""
    # flock, so a process that dies inside leaves nothing held.
    Path(directory).mkdir(parents=True, exist_ok=True)
    with open(Path(directory) / ".lock", "w") as f:
        if os.name == "nt":
            windows.lock(f, waiting)
        else:
            try:
                fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                waiting()
                fcntl.flock(f, fcntl.LOCK_EX)
        yield


def describe(c):
    return f"{c['key']}\tpid {c['pid']}\t{c.get('cwd') or ''}\t{c.get('note') or ''}"


class Held(Exception):
    pass


def found(directory):
    claims = (read(p) for p in sorted(Path(directory).glob("*.json")))
    return [c for c in claims if c]


def claim(directory, target, pid, note="", removing=None, succeeds=None):
    """Takes target for pid; raises Held if a live process has it, unless that
    claim is session succeeds's, resumed under pid. With removing,
    a git common dir, takes it to delete: nothing may be held inside it either,
    and nothing inside it can be claimed until it is released."""
    start = started(pid) if pid > 0 else False
    if not start:
        raise ProcessLookupError(f"cannot read when pid {pid} started")
    key, is_path = target_key(target)
    c = {
        "key": key,
        "path": is_path,
        "pid": pid,
        "start": start,
        "note": note,
        "cwd": os.getcwd(),
        "session": os.environ.get("CLAUDE_CODE_SESSION_ID"),
        "claimed": int(time.time()),
        "removing": removing is not None,
    }
    path = claim_file(directory, key)
    with guard(directory):
        old = read(path)
        resumed = succeeds and old and old.get("session") == succeeds
        if claim_live(old) and not (resumed and not old.get("removing")):
            raise Held(describe(old))
        if removing is not None:
            for holder in holders(key, directory, removing, tree=True):
                raise Held(holder)
        for c2 in found(directory) if is_path else []:
            if c2.get("removing") and inside(key, c2["key"]) and claim_live(c2):
                raise Held(describe(c2))
        # Renamed over in whole: a reader sees the old claim or the new, never none or half.
        tmp = path.with_suffix(f".{os.getpid()}.tmp")
        try:
            tmp.write_text(json.dumps(c, indent=2) + "\n")
            os.replace(tmp, path)
        finally:
            tmp.unlink(missing_ok=True)


def release(directory, target, pid):
    """Drops pid's claim, or a dead one; raises Held if another process has it."""
    path = claim_file(directory, target_key(target)[0])
    if not path.exists():
        return
    with guard(directory):
        old = read(path)
        if claim_live(old) and old["pid"] != pid:
            raise Held(describe(old))
        path.unlink(missing_ok=True)


def inside(path, parent):
    return path.startswith(parent.rstrip(os.sep) + os.sep)


def holders(target, directory, common, tree=False, but=None):
    """What live claims and locks stand on target, leaving out pid but's claims.
    With tree, only those that removing it would break: a claim on a directory
    above does not count."""
    key, is_path = target_key(target)
    trees = worktrees(common) if is_path else []

    def stands(c):
        holder = c["key"]
        if holder == key:
            return True
        if not (is_path and c.get("path")):
            return False
        if inside(holder, key):
            return True
        if tree or not inside(key, holder):
            return False
        # A worktree nested in a claimed checkout is another tree, not part of it.
        return not any(
            inside(t, holder) and (t == key or inside(key, t)) for t, _ in trees
        )

    others = [c for c in found(directory) if c["pid"] != but and stands(c)]
    held = [describe(c) for c in others if claim_live(c)]
    for path, reason in trees:
        if reason is None or not stands({"key": path, "path": True}):
            continue
        if lock_live(reason):
            held.append(f"{path}\tlocked\t{reason}")
    return held


def who(state, common):
    out = []
    for p in sorted((state / "claims").glob("*.json")):
        c = read(p)
        if c is None:
            out.append(f"claim\tcorrupt\t{p}")
        else:
            out.append(f"claim\t{'live' if claim_live(c) else 'dead'}\t{describe(c)}")
    for p in sorted(state.glob("*.json")):
        try:
            s = json.loads(p.read_text())
            if s.get("state") not in ("starting", "running"):
                continue
            life = "live" if live(s.get("pid"), None) else "dead"
            out.append(
                f"task\t{life}\t{s.get('slug')}\tpid {s.get('pid')}"
                f"\t{s.get('worktree')}\t{s['state']}"
            )
        except (OSError, ValueError, AttributeError):
            continue
    for path, reason in worktrees(common):
        if reason is not None:
            life = "live" if lock_live(reason) else "dead"
            out.append(f"lock\t{life}\t{path}\t{reason}")
    return out


def owner_pid(pid):
    # An agent's shell dies with its call; the session that ran it is the owner.
    session = os.environ.get("CLAUDE_PID", "")
    return pid or (int(session) if session.isdigit() else os.getppid())


def main(argv=None):
    p = argparse.ArgumentParser(prog="claims.py", description=__doc__)
    sub = p.add_subparsers(dest="cmd", required=True)
    sub.add_parser("who", help="list claims, running tasks and worktree locks")
    c = sub.add_parser("claim", help="take a target; exits 1 if it is held")
    c.add_argument("target")
    c.add_argument("--note", default="")
    c.add_argument(
        "--removing",
        action="store_true",
        help="take it to delete it: refused too by a claim inside it or a lock",
    )
    r = sub.add_parser("release", help="give a target up, or clear a dead claim")
    r.add_argument("target")
    for sp in (c, r):
        sp.add_argument(
            "--pid",
            type=int,
            help="owning process (default: $CLAUDE_PID, else the caller)",
        )
    k = sub.add_parser("check", help="print who holds a target; exits 1 if anyone does")
    k.add_argument("target", nargs="+")
    k.add_argument(
        "--tree",
        action="store_true",
        help="only what removing the directory would break",
    )
    a = p.parse_args(argv)
    state = state_dir()
    directory = state / "claims"
    if a.cmd == "who":
        print("\n".join(who(state, common_dir())) or "nothing held")
        return 0
    if a.cmd == "check":
        common = common_dir()
        held = [h for t in a.target for h in holders(t, directory, common, a.tree)]
        if held:
            print("\n".join(dict.fromkeys(held)))
        return 1 if held else 0
    try:
        if a.cmd == "claim":
            removing = common_dir() if a.removing else None
            claim(directory, a.target, owner_pid(a.pid), a.note, removing)
        else:
            release(directory, a.target, owner_pid(a.pid))
    except Held as e:
        print(f"held: {e}", file=sys.stderr)
        return 1
    except ProcessLookupError as e:
        print(e, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
