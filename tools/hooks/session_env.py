"""SessionStart: a session's cargo gets the shared compile cache, where sccache is installed.

If cargo then waits without a word, the sccache server hangs: put `RUSTC_WRAPPER=` before
the command, or stop the server with `pkill sccache`.
"""
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

MANAGED = {
    "darwin": "/Library/Application Support/ClaudeCode",
    "linux": "/etc/claude-code",
    "win32": "C:/Program Files/ClaudeCode",
}


def checkout(project):
    """The main checkout, where Claude keeps a worktree's local settings; None if git cannot say."""
    try:
        git = ["git", "-C", str(project), "rev-parse", "--path-format=absolute", "--git-common-dir"]
        out = subprocess.run(git, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None
    return Path(out).parent if out else None


def settings_files(env):
    """Claude's settings, the one that wins first, or None when they cannot all be named.
    `--settings` is not to be seen from here."""
    at = Path(env.get("CLAUDE_PROJECT_DIR") or ".")
    main = checkout(at)
    if main is None:
        return None
    project = at / ".claude"
    user = Path(env.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
    directory = MANAGED.get(sys.platform)
    if directory is None:
        return None
    managed = Path(directory)
    drop_ins = sorted((managed / "managed-settings.d").glob("*.json"), reverse=True)
    return [
        *drop_ins,
        managed / "managed-settings.json",
        main / ".claude" / "settings.local.json",
        project / "settings.local.json",
        project / "settings.json",
        user / "settings.json",
    ]


def sandboxed(files):
    """Whether Claude sandboxes the shell; yes too when that cannot be told."""
    if files is None:
        return True
    on = None
    for f in files:
        try:
            value = json.loads(f.read_text(encoding="utf-8")).get("sandbox", {}).get("enabled")
        except FileNotFoundError:
            continue
        except (OSError, ValueError, AttributeError):
            return True
        if on is None:
            on = value
    return on not in (None, False)


def main(env):
    # A wrapper already chosen stands, an empty one too: the harness sets that for
    # a sandboxed agent, which cannot reach the cache and fails every rustc call.
    out = env.get("CLAUDE_ENV_FILE")
    if not out or "RUSTC_WRAPPER" in env or not shutil.which("sccache") or sandboxed(settings_files(env)):
        return
    with open(out, "a", encoding="utf-8", newline="\n") as f:
        f.write('export RUSTC_WRAPPER=sccache\nexport SCCACHE_CACHE_SIZE="${SCCACHE_CACHE_SIZE:-30G}"\n')


if __name__ == "__main__":
    main(os.environ)
