#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# ///
import importlib.util
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "agentic"))
import harness  # noqa: E402

_spec = importlib.util.spec_from_file_location(
    "claude_engine", Path(__file__).resolve().parent.parent / "claude" / "claude.py"
)
claude = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(claude)

BASE_URL = "https://openrouter.ai/api"
# Only reachable with --paid; free models never move it.
TOTAL_USD = float(os.environ.get("OPENROUTER_TOTAL_USD", "5"))


def free(model):
    return model.endswith(":free")


def api_key():
    key = os.environ.get("OPENROUTER_API_KEY")
    env_file = harness.root() / ".env"
    if not key and env_file.exists():
        for line in env_file.read_text().splitlines():
            name, sep, value = line.partition("=")
            if sep and name.strip() in ("OPENROUTER", "OPENROUTER_API_KEY"):
                key = value.strip().strip("'\"")
    if not key:
        sys.exit("no API key: set OPENROUTER_API_KEY in the environment or .env")
    return key


def ledger():
    return harness.logs() / "openrouter-spend.ndjson"


def rows():
    return harness.read_ledger(ledger())


def spent():
    return sum((r["usd"] for r in rows()[0]), 0.0)


def spend_report():
    entries, skipped = rows()
    total = sum((row["usd"] for row in entries), 0.0)
    return {
        "total": round(total, 4),
        "cap": TOTAL_USD,
        "remaining": round(TOTAL_USD - total, 4),
        "tasks": harness.totals(entries, "task"),
        "models": harness.totals(entries, "model"),
        "kinds": harness.totals(entries, "kind"),
        "recent": [
            dict(
                row,
                at=harness.stamp(row["at"]),
            )
            for row in entries[-10:]
        ],
        "skipped": skipped,
        "lost": harness.unrecovered_lost(entries),
    }


def spend(engine, args):
    report = spend_report()
    if args.json:
        print(json.dumps(report, indent=2))
        return 0
    print(
        f"spent {report['total']:.2f} USD on paid models of "
        f"OPENROUTER_TOTAL_USD={report['cap']:.0f}, "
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


class OpenRouter(claude.Claude):
    name = "openrouter"
    label = "OpenRouter"
    model = os.environ.get("OPENROUTER_MODEL", "nvidia/nemotron-3-ultra-550b-a55b:free")

    def add_args(self, sp):
        super().add_args(sp)
        sp.add_argument(
            "--paid",
            action="store_true",
            help="allow a model id that does not end in :free",
        )

    def add_commands(self, sub):
        s = sub.add_parser("spend", help="what paid models have cost, from the ledger")
        s.add_argument("--json", action="store_true")
        s.set_defaults(fn=spend)

    def version(self):
        return f"openrouter via {super().version()}"

    def env(self, args, env):
        if not free(args.model) and not getattr(args, "paid", False):
            sys.exit(f"{args.model} is not a :free model; pass --paid to allow it")
        if (
            not free(args.model)
            and not harness.spend_on_server()
            and spent() + args.budget > TOTAL_USD
        ):
            sys.exit(
                f"spent {spent():.2f} USD; another {args.budget:.2f} would pass "
                f"OPENROUTER_TOTAL_USD={TOTAL_USD:.0f}"
            )
        self.used_model = args.model
        # Claude.env cannot be reused: it reads the Anthropic key and checks
        # the Claude ledger. Every ANTHROPIC_* goes so none can reach OpenRouter.
        env = {
            k: v
            for k, v in env.items()
            if not (
                k == "CLAUDECODE"
                or k.startswith(("CLAUDE_CODE_", "CLAUDE_AGENT_", "ANTHROPIC_"))
            )
        }
        env["ANTHROPIC_BASE_URL"] = BASE_URL
        env["ANTHROPIC_API_KEY"] = api_key()
        # The CLI also calls a small background model (Bash prefix checks,
        # titles) under a Claude name, which OpenRouter would bill; every
        # model slot is pinned to the one this run chose.
        for slot in (
            "ANTHROPIC_SMALL_FAST_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "CLAUDE_CODE_SUBAGENT_MODEL",
        ):
            env[slot] = args.model
        return env

    def command(self, prompt, mode, args, schema, conversation=None):
        cmd = super().command(prompt, mode, args, schema, conversation)
        if free(args.model):
            # The CLI's price for an unknown model is a guess; a free run
            # must not end on a budget it never spent.
            i = cmd.index("--max-budget-usd")
            del cmd[i : i + 2]
        return cmd

    def parse(self, ev, result, denied):
        super().parse(ev, result, denied)
        # The CLI prices models it does not know by guess.
        if ev.get("type") == "result" and free(self.used_model or ""):
            result["cost_usd"] = 0.0

    def settle(self, label, result, kind="run", turn=None):
        paid = not free(self.used_model or "")
        usd = result.get("cost_usd", 0.0) if paid else 0.0
        entry = harness.ledger_entry(
            label,
            usd,
            self.used_model,
            kind,
            turn,
            result.get("usage"),
            paid and "cost_usd" not in result,
            result,
        )
        with open(ledger(), "a") as f:
            f.write(json.dumps(entry) + "\n")


if __name__ == "__main__":
    harness.main(OpenRouter())
