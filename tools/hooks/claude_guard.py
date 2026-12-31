"""Claude Code PreToolUse hook: refuses the Bash habits AGENTS.md forbids."""

import json
import os
import re
import shlex
import subprocess
import sys

OPERATORS = "();<>|&`\n"
MOON_SYNC_SAFE = {"codeowners", "hooks", "config-schemas"}
# AGENTS.md has work happen in a worktree, never on the branches every session shares.
SHARED = {"dev", "main"}
# Approving a deployment to a protected environment: POST .../actions/runs/<id>/pending_deployments.
DEPLOY_APPROVAL = re.compile(r"actions/runs/[^/\s]+/pending_deployments")


def segments(command):
    """Simple commands of a shell line; quoted text, a quoted `$(cat <<EOF ...)` too, stays one word."""
    lex = shlex.shlex(command, posix=True, punctuation_chars=OPERATORS)
    lex.whitespace = " \t\r"
    lex.whitespace_split = True
    try:
        tokens = list(lex)
    except ValueError:
        tokens = command.split()
    segment = []
    for t in tokens:
        if t and set(t) <= set(OPERATORS):
            yield segment
            segment = []
        else:
            segment.append(t)
    yield segment


def words(tokens):
    while tokens and re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*=.*", tokens[0]):
        tokens = tokens[1:]
    while tokens and tokens[0] in ("rtk", "proxy", "command", "exec", "env"):
        tokens = tokens[1:]
    return tokens


def git_parts(tokens):
    """Splits `git [globals] sub args` into (dir, sub, args)."""
    where, i = None, 1
    while i < len(tokens):
        t = tokens[i]
        if t == "-C" and i + 1 < len(tokens):
            where = tokens[i + 1]
            i += 2
        elif t in ("-c", "--git-dir", "--work-tree", "--namespace") and i + 1 < len(tokens):
            i += 2
        elif t.startswith("-"):
            i += 1
        else:
            return where, t, tokens[i + 1 :]
    return where, None, []


def short_flags(args):
    return {c for a in args if a.startswith("-") and not a.startswith("--") for c in a[1:]}


def branch(cwd):
    r = subprocess.run(
        ["git", "-C", cwd or ".", "symbolic-ref", "--short", "-q", "HEAD"],
        capture_output=True,
        text=True,
        check=False,
    )
    return r.stdout.strip()


def check_git(where, sub, args, cwd):
    if sub == "add":
        if {"-A", "--all", ".", ":/", "-u", "--update"} & set(args) or {"A", "u"} & short_flags(args):
            return "never stage everything: `git add <paths>`, parallel sessions share this tree"
    if sub == "commit":
        if "--" not in args or args.index("--") == len(args) - 1:
            return "commit explicit paths: `git commit -m ... -- <paths>`"
        if "--all" in args or "a" in short_flags(args[: args.index("--")]):
            return "`git commit -a` sweeps in other sessions' work; name the paths"
    if sub == "checkout" and ("--" in args or "." in args):
        return "`git checkout <path>` resets the whole file to HEAD, eating other sessions' edits"
    if sub == "restore":
        staged = "--staged" in args or "S" in short_flags(args)
        worktree = "--worktree" in args or "W" in short_flags(args)
        if not staged or worktree:
            return "`git restore` of the worktree discards other sessions' edits; only `--staged` is allowed"
    if sub == "reset" and "--hard" in args:
        here = cwd
        if where:
            if os.name == "nt":
                # Git Bash writes C:/ as /c/.
                where = re.sub(r"^/([A-Za-z])(?=/|$)", r"\1:", where)
            here = os.path.join(cwd or "", where)
        if branch(here) in SHARED:
            return "never reset shared dev or main: parallel sessions commit between your commands"
    return None


def check(command, cwd):
    for segment in segments(command):
        tokens = words(segment)
        if not tokens:
            continue
        if tokens[0] == "git":
            why = check_git(*git_parts(tokens), cwd)
            if why:
                return why
        if tokens[0] == "moon" and len(tokens) > 1 and tokens[1] == "sync":
            if len(tokens) == 2 or tokens[2] not in MOON_SYNC_SAFE:
                return "no `moon sync`: its rust and typescript writers can rewrite Cargo.toml and tsconfigs"
        if any(DEPLOY_APPROVAL.search(t) for t in tokens):
            return "deployment approvals are the owner's: a protected environment waits for them in GitHub"
    return None


def main():
    try:
        event = json.load(sys.stdin)
        command = (event.get("tool_input") or {}).get("command") or ""
        why = check(command, event.get("cwd"))
    except Exception:  # noqa: BLE001 - a broken guard must not block every command
        return 0
    if why:
        print(f"refused by tools/hooks/claude_guard.py: {why}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
