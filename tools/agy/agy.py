#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# ///
import json
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "agentic"))
import harness  # noqa: E402


def agy_bin():
    found = shutil.which("agy") or str(Path.home() / ".local/bin/agy")
    if not Path(found).exists():
        sys.exit("agy not found; install with the antigravity cli installer")
    return found


class Agy(harness.Engine):
    name = "agy"
    label = "Antigravity"
    model = "gemini-4-hydrogen-high"

    def version(self):
        r = subprocess.run(
            [agy_bin(), "--version"], check=False, capture_output=True, text=True
        )
        return f"agy {r.stdout.strip()}"

    def command(self, prompt, mode, args, schema, conversation=None):
        perms = harness.permissions(args)
        settings = {
            "permissions": {
                "allow": [f"command({c})" for c in perms["allow"]],
                "deny": [f"command({c})" for c in perms["deny"]],
            }
        }
        cmd = [
            agy_bin(),
            "-p",
            prompt,
            "--mode",
            {"edit": "accept-edits", "plan": "plan"}[mode],
            "--sandbox",
            "--model",
            args.model,
            "--output-format",
            "stream-json",
            "--settings",
            json.dumps(settings),
            "--json-schema",
            json.dumps(schema),
            "--print-timeout",
            f"{args.timeout}s",
        ]
        if conversation:
            cmd += ["--conversation", conversation]
        if args.effort:
            cmd += ["--effort", args.effort]
        return cmd

    def parse(self, ev, result, denied):
        if ev.get("event") == "init":
            result["conversation_id"] = ev.get("conversation_id")
        elif ev.get("event") == "result":
            result.update(ev["result"])
        step = ev.get("step_update") or {}
        info = step.get("tool_info") or {}
        msg = (info.get("error") or {}).get("message", "")
        # denied_actions names only the tool kind; the call itself is what a
        # rerun needs to --allow.
        if step.get("state") == "ERROR" and "denied permission" in msg:
            params = info.get("parameters") or {}
            denied.append(
                params.get("CommandLine")
                or (json.dumps(params) if params else info.get("name"))
            )

    def failed(self, result):
        # agy reports SUCCESS even when headless mode auto-denied the action it
        # stopped on; the denial is the failure.
        return super().failed(result) or bool(result.get("denied_actions"))


if __name__ == "__main__":
    harness.main(Agy())
