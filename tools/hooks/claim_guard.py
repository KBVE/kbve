"""Claude Code hooks: `start` claims the session's worktree and prints `who`, `end`
gives it back, `edit` refuses a write in a worktree another live session holds."""

import json
import os
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "agentic"))
import claims  # noqa: E402


def parent(pid):
    if os.name == "nt":
        return claims.windows.parent(pid)
    try:
        if Path(f"/proc/{pid}/stat").exists():
            return int(Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[1])
        out = subprocess.run(
            ["ps", "-o", "ppid=", "-p", str(pid)],
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        ).stdout
        return int(out.strip())
    except (OSError, ValueError, IndexError, subprocess.SubprocessError):
        return 0


def mine():
    """This hook's ancestors: the session, and any harness that started it."""
    pids, pid = set(), os.getpid()
    while pid > 1 and pid not in pids:
        pids.add(pid)
        pid = parent(pid)
    owner = claims.owner_pid(None)
    return pids | {owner}


def tree_of(path, common):
    """The linked worktree path lies in, the innermost if they nest."""
    path = os.path.realpath(path)
    trees = [t for t, _ in claims.worktrees(common)]
    inside = [t for t in trees if path == t or claims.inside(path, t)]
    # By inode too: a case-insensitive volume takes another spelling of the same tree,
    # and a lexical hit in an outer tree must not hide an inner one.
    ids = {}
    for t in trees:
        try:
            st = os.stat(t)
        except OSError:
            continue
        ids[(st.st_dev, st.st_ino)] = t
    while True:
        try:
            st = os.stat(path)
            if (st.st_dev, st.st_ino) in ids:
                inside.append(ids[(st.st_dev, st.st_ino)])
                break
        except OSError:
            pass
        up = os.path.dirname(path)
        if up == path:
            break
        path = up
    return max(inside, key=len) if inside else None


def locked_by(tree, common, pids):
    """Pid-bearing locks on tree held by a live process outside pids. A lock
    with no pid was set by hand and guards removal, not edits."""
    held = []
    for path, reason in claims.worktrees(common):
        if path != tree or reason is None:
            continue
        m = claims.LOCK_PID.search(reason)
        if m and int(m[1]) not in pids and claims.lock_live(reason):
            held.append(f"{path}\tlocked\t{reason}")
    return held


def others(tree, directory, common, pids, session):
    """Live claims and pid-bearing locks on tree held by somebody else."""
    held = []
    for c in claims.found(directory):
        if c["key"] != tree or c["pid"] in pids or (session and c.get("session") == session):
            continue
        if claims.claim_live(c):
            held.append(claims.describe(c))
    return held + locked_by(tree, common, pids)


def edit(event):
    tool = event.get("tool_input") or {}
    target = tool.get("file_path") or tool.get("notebook_path")
    if not target:
        return None
    if not os.path.isabs(target):
        target = os.path.join(event.get("cwd") or os.getcwd(), target)
    common = claims.common_dir()
    tree = tree_of(target, common)
    if tree is None:
        return None
    held = others(tree, claims.state_dir() / "claims", common, mine(), event.get("session_id"))
    if not held:
        return None
    return (
        f"{tree} is held by another live session:\n"
        + "\n".join(held)
        + "\nAsk its owner (ListAgents, SendMessage); never take it over."
    )


def start(event):
    common = claims.common_dir()
    tree = tree_of(event.get("cwd") or os.getcwd(), common)
    lines = []
    directory = claims.state_dir() / "claims"
    if tree is not None:
        lines += claim_tree(tree, directory, common, event.get("session_id") or "")
    live = [w for w in claims.who(claims.state_dir(), common) if "\tlive\t" in w]
    if live:
        lines += ["Held on this machine (tools/agentic/claims.py who):", *live]
    return "\n".join(lines)


def claim_tree(tree, directory, common, session):
    pids, owner = mine(), claims.owner_pid(None)
    path = claims.claim_file(directory, tree)
    held = claims.read(path)
    if claims.claim_live(held) and held["pid"] in pids:
        return []
    locks = locked_by(tree, common, pids)
    if locks:
        return ["warning: this worktree is locked by another live process:", *locks]
    os.environ.setdefault("CLAUDE_CODE_SESSION_ID", session)
    try:
        claims.claim(directory, tree, owner, note(session), succeeds=session or None)
    except claims.Held as e:
        return [f"warning: this worktree is held by another live session: {e}"]
    return []


def note(session):
    return f"claude session {session}".strip()


def end(event):
    """Gives back the claims start took, wherever the session has since moved."""
    directory, owner = claims.state_dir() / "claims", claims.owner_pid(None)
    mark = note(event.get("session_id") or "")
    for c in claims.found(directory):
        if c["pid"] == owner and c.get("note") == mark:
            try:
                claims.release(directory, c["key"], owner)
            except claims.Held:
                pass


def main(argv):
    mode = argv[1] if len(argv) > 1 else ""
    try:
        event = json.load(sys.stdin)
        if mode == "edit":
            why = edit(event)
            if why:
                print(f"refused by tools/hooks/claim_guard.py: {why}", file=sys.stderr)
                return 2
        elif mode == "start":
            out = start(event)
            if out:
                print(out)
        elif mode == "end":
            end(event)
    except Exception as e:  # noqa: BLE001 - a broken hook must not block the session
        print(f"warning: tools/hooks/claim_guard.py failed open: {e!r}", file=sys.stderr)
        return 0
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
