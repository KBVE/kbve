#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# ///
import atexit
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "agentic"))
import harness  # noqa: E402


def extension_version(path):
    tag = path.parts[-4].removeprefix("openai.chatgpt-")
    return [int(n) for n in re.findall(r"\d+", tag)]


def codex_bin():
    found = shutil.which("codex")
    if not found:
        # The binary ships inside the VS Code extension, not on PATH.
        installed = sorted(
            (Path.home() / ".vscode/extensions").glob(
                "openai.chatgpt-*/bin/macos-aarch64/codex"
            ),
            key=extension_version,
        )
        found = str(installed[-1]) if installed else None
    if not found:
        sys.exit("codex not found on PATH or in ~/.vscode/extensions/openai.chatgpt-*")
    return found


def strict(schema):
    # OpenAI's strict structured output refuses an object that leaves
    # additionalProperties open or any property optional.
    if isinstance(schema, list):
        return [strict(s) for s in schema]
    if not isinstance(schema, dict):
        return schema
    out = {k: strict(v) for k, v in schema.items()}
    if out.get("type") == "object" or "properties" in out:
        out["additionalProperties"] = False
        out["required"] = list(out.get("properties", {}))
    return out


def schema_file(schema):
    fd, path = tempfile.mkstemp(prefix="codex-schema-", suffix=".json")
    with os.fdopen(fd, "w") as f:
        json.dump(strict(schema), f)
    atexit.register(lambda: Path(path).unlink(missing_ok=True))
    return path


class Codex(harness.Engine):
    name = "codex"
    label = "Codex"
    # Empty leaves the CLI's own default: --model is only passed when set.
    model = os.environ.get("CODEX_MODEL", "")
    denial_ends_turn = False

    def version(self):
        r = subprocess.run(
            [codex_bin(), "--version"], check=False, capture_output=True, text=True
        )
        return r.stdout.strip() or "codex"

    def env(self, args, env):
        # A key in the environment would win over the ChatGPT login and bill
        # the API instead of the plan.
        return {
            k: v
            for k, v in env.items()
            if not (
                k in ("OPENAI_API_KEY", "CODEX_API_KEY", "CLAUDECODE")
                or k.startswith(("CLAUDE_CODE_", "CLAUDE_AGENT_"))
            )
        }

    def command(self, prompt, mode, args, schema, conversation=None):
        # resume takes its options after the subcommand and has no --sandbox,
        # so the sandbox goes in as config, which both forms accept.
        cmd = [codex_bin(), "exec"] + (["resume"] if conversation else [])
        cmd += [
            "--json",
            "--skip-git-repo-check",
            "--ignore-user-config",
            "-c",
            f'sandbox_mode="{ {"edit": "workspace-write", "plan": "read-only"}[mode] }"',
            "-c",
            "sandbox_workspace_write.network_access=false",
            # A command needing escalation is refused and reported to the
            # model rather than waiting on a prompt nobody can answer.
            "-c",
            'approval_policy="never"',
            "--output-schema",
            schema_file(schema),
        ]
        if args.model:
            cmd += ["--model", args.model]
        if args.effort:
            # Claude's top level; codex stops at xhigh and refuses the rest.
            effort = {"max": "xhigh"}.get(args.effort, args.effort)
            cmd += ["-c", f'model_reasoning_effort="{effort}"']
        if conversation:
            cmd.append(conversation)
        return cmd + [prompt]

    def parse(self, ev, result, denied):
        kind = ev.get("type")
        if kind == "thread.started":
            if ev.get("thread_id"):
                result["conversation_id"] = ev["thread_id"]
        elif kind == "item.completed":
            item = ev.get("item") or {}
            if item.get("type") == "agent_message":
                text = item.get("text") or ""
                result["response"] = text
                try:
                    parsed = json.loads(text)
                except json.JSONDecodeError:
                    parsed = None
                result["structured_output"] = (
                    parsed if isinstance(parsed, dict) else None
                )
            elif item.get("type") == "command_execution" and item.get("status") in (
                "declined",
                "denied",
            ):
                denied.append(item.get("command") or "command")
        elif kind == "turn.completed":
            # Terminal, so it also clears an earlier transient `error` event
            # such as a reconnect that the turn recovered from.
            result["status"] = "SUCCESS"
            if ev.get("usage"):
                result["usage"] = ev["usage"]
        elif kind in ("turn.failed", "error"):
            err = ev.get("error")
            msg = err.get("message") if isinstance(err, dict) else None
            msg = msg or ev.get("message") or kind
            result["status"] = f"{kind}: {msg}"
            result["error"] = msg


if __name__ == "__main__":
    harness.main(Codex())
