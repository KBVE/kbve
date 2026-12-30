#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# ///
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "agentic"))
import harness  # noqa: E402

# A run bills the API key, not the subscription. These cap one turn and the
# key's whole spend, so a loop cannot drain it unnoticed.
TURN_USD = float(os.environ.get("CLAUDE_TURN_USD", "2"))
TOTAL_USD = float(os.environ.get("CLAUDE_TOTAL_USD", "180"))


def login():
    """CLAUDE_AUTH=login: a worker machine's own Claude Code sign-in pays, not the API key."""
    return os.environ.get("CLAUDE_AUTH") == "login"


def claude_bin():
    found = shutil.which("claude")
    if not found:
        sys.exit("claude not found on PATH")
    return found


def api_key():
    key = os.environ.get("ANTHROPIC_API_KEY")
    env_file = harness.root() / ".env"
    if not key and env_file.exists():
        for line in env_file.read_text().splitlines():
            name, sep, value = line.partition("=")
            if sep and name.strip() in ("ANTHROPIC_API_KEY", "CLAUDE"):
                key = value.strip().strip("'\"")
    if not key:
        sys.exit("no API key: set ANTHROPIC_API_KEY in the environment or .env")
    return key


def ledger():
    return harness.logs() / "claude-spend.ndjson"


def ledger_rows():
    return harness.read_ledger(ledger())


stamp = harness.stamp


def spent():
    return sum((row["usd"] for row in ledger_rows()[0]), 0.0)


def spend_report():
    rows, skipped = ledger_rows()
    total = sum((row["usd"] for row in rows), 0.0)
    return {
        "total": round(total, 4),
        "cap": TOTAL_USD,
        "remaining": round(TOTAL_USD - total, 4),
        "tasks": harness.totals(rows, "task"),
        "models": harness.totals(rows, "model"),
        "kinds": harness.totals(rows, "kind"),
        "recent": [dict(row, at=stamp(row["at"])) for row in rows[-10:]],
        "skipped": skipped,
        "lost": harness.unrecovered_lost(rows),
    }


def spend(engine, args):
    report = spend_report()
    if args.json:
        print(json.dumps(report, indent=2))
        return 0
    print(
        f"spent {report['total']:.2f} USD of CLAUDE_TOTAL_USD={report['cap']:.0f}, "
        f"{report['remaining']:.2f} remaining"
    )
    if harness.spend_on_server():
        print(f"AGENTIC_SPEND=server: {ledger()} holds this machine's runs, not the total")
    if report["skipped"]:
        print(f"skipped {report['skipped']} malformed ledger line(s)")
    if report["lost"]:
        print(f"{report['lost']} turn(s) ended before reporting a cost; the total misses them")
    if report["tasks"]:
        print("\nby task:")
        for t in report["tasks"]:
            print(f"  {t['usd']:8.4f}  {t['runs']:4d}  {t['task']}")
    for key, name in (("model", "models"), ("kind", "kinds")):
        if report[name]:
            print(f"\nby {key}:")
            for t in report[name]:
                print(f"  {t['usd']:8.4f}  {t['runs']:4d}  {t[key]}")
    if report["recent"]:
        print("\nrecent:")
        for row in report["recent"]:
            print(f"  {row['at']}  {row['usd']:8.4f}  {row['task']}")
    return 0


class Claude(harness.Engine):
    name = "claude"
    label = "Claude"
    model = "claude-sonnet-5-5"
    denial_ends_turn = False

    # Settled after the turn, which only sees the label and the result.
    used_model = None

    def add_args(self, sp):
        sp.add_argument(
            "--budget",
            type=float,
            default=TURN_USD,
            help="USD cap for this turn (CLAUDE_TURN_USD)",
        )

    def add_commands(self, sub):
        s = sub.add_parser("spend", help="what the API key has cost, from the ledger")
        s.add_argument("--json", action="store_true")
        s.set_defaults(fn=spend)

    def version(self):
        r = subprocess.run(
            [claude_bin(), "--version"], check=False, capture_output=True, text=True
        )
        return f"claude {r.stdout.strip()}"

    def env(self, args, env):
        if not login() and not harness.spend_on_server() and spent() + args.budget > TOTAL_USD:
            sys.exit(
                f"spent {spent():.2f} USD; another {args.budget:.2f} would pass "
                f"CLAUDE_TOTAL_USD={TOTAL_USD:.0f}"
            )
        # Called from inside a Claude Code session, the child inherits its
        # CLAUDECODE / CLAUDE_CODE_* markers and runs as part of that session,
        # which the API refuses on a plain key ("credit balance is too low").
        env = {
            k: v
            for k, v in env.items()
            if not (
                k == "CLAUDECODE" or k.startswith(("CLAUDE_CODE_", "CLAUDE_AGENT_"))
            )
        }
        if login():
            env.pop("ANTHROPIC_API_KEY", None)
        else:
            env["ANTHROPIC_API_KEY"] = api_key()
        return env

    def preamble(self):
        # --bare skips CLAUDE.md discovery; this repo's rules live in AGENTS.md.
        return "Read AGENTS.md before anything else. "

    def command(self, prompt, mode, args, schema, conversation=None):
        self.used_model = args.model
        perms = harness.permissions(args)
        allow = ["Read", "Glob", "Grep", "Edit", "Write"]
        allow += [f"Bash({c}:*)" for c in perms["allow"]]
        # The Bash rules below do not reach Windows' other shell.
        deny = ["WebFetch", "WebSearch", "Agent", "PowerShell"]
        deny += [f"Bash({c}:*)" for c in perms["deny"]]
        settings = {
            # Without autoAllowBashIfSandboxed off, the sandbox would wave
            # through every command the allow list leaves out.
            "sandbox": {"enabled": True, "autoAllowBashIfSandboxed": False},
        }
        cmd = [
            claude_bin(),
            "-p",
            prompt,
            "--setting-sources",
            "project",
            "--settings",
            json.dumps(settings),
            "--permission-mode",
            {"edit": "acceptEdits", "plan": "plan"}[mode],
            "--model",
            args.model,
            "--output-format",
            "stream-json",
            "--verbose",
            "--json-schema",
            json.dumps(schema),
        ]
        if not login():
            # --bare authenticates with ANTHROPIC_API_KEY only and never reads
            # the OAuth login, so a run cannot spend the subscription's limit.
            cmd += ["--bare", "--max-budget-usd", str(round(self.session_usd + args.budget, 6))]
        if conversation:
            cmd += ["--resume", conversation]
        if args.effort:
            cmd += ["--effort", args.effort]
        # Last: both take a variable number of values.
        return cmd + ["--allowedTools", *allow, "--disallowedTools", *deny]

    def parse(self, ev, result, denied):
        if ev.get("type") == "system" and ev.get("subtype") == "init":
            result["conversation_id"] = ev.get("session_id")
            result["key_source"] = ev.get("apiKeySource")
        elif ev.get("type") == "result":
            ok = ev.get("subtype") == "success" and not ev.get("is_error")
            result.update(
                # An API error (billing, auth) still arrives as subtype
                # success, flagged only by is_error and terminal_reason.
                status="SUCCESS"
                if ok
                else ev.get("terminal_reason") or ev.get("subtype"),
                response=ev.get("result", ""),
                structured_output=ev.get("structured_output"),
                usage=ev.get("usage"),
            )
            # Without a total the turn's spend is unknown, and settle marks it lost.
            if isinstance(ev.get("total_cost_usd"), (int, float)):
                result["cost_usd"] = ev["total_cost_usd"]
            for d in ev.get("permission_denials") or []:
                tool_input = d.get("tool_input") or {}
                denied.append(
                    tool_input.get("command")
                    or f"{d.get('tool_name')} {json.dumps(tool_input)}"
                )

    def settle(self, label, result, kind="run", turn=None):
        if login():
            return
        # Its own file, not the task state: drop and the sweep delete states,
        # and the total cap has to outlive them.
        entry = harness.ledger_entry(
            label,
            result.get("cost_usd", 0.0),
            self.used_model,
            kind,
            turn,
            result.get("usage"),
            "cost_usd" not in result,
            result,
        )
        with open(ledger(), "a") as f:
            f.write(json.dumps(entry) + "\n")


if __name__ == "__main__":
    harness.main(Claude())
