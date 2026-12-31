"""Picks a metrics-filed bug the triage loop may work on, and claims it on GitHub."""

import argparse
import json
import os
import re
import socket
import subprocess
import sys
import urllib.parse
from dataclasses import dataclass
from datetime import datetime, timedelta, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import triage  # noqa: E402

# metrics-triage's account, by id: a login can be reused, an id cannot. The id is
# configuration, as nothing in this repository files the bugs yet.
FILER = int(os.environ.get("KBVE_TRIAGE_FILER") or 0)
CLAIM_LABEL = "agent::claude"
# The branches claude.py cuts for a task named bug-<number>: trunk/claude-bug-<number>-<epoch>.
BRANCH_ROOT = "trunk/claude-bug-"

MIN_EVENTS = 10
MIN_SESSIONS = 3
MIN_AGE = timedelta(hours=6)
MAX_ATTEMPTS = 2
RUNS_PER_DAY = 3
RUNS_PER_PASS = 1

CLAIM = re.compile(r"<!-- triage-agent: issue=(\d+) host=([\w.-]+) run=(\d+) -->")


def branch_prefix(number):
    return f"{BRANCH_ROOT}{number}-"


def claim_marker(number, host, run):
    return f"<!-- triage-agent: issue={number} host={host} run={run} -->"


def when(text):
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def claims(notes, number):
    """The claim comments on an issue, by anyone: a forged one only holds the loop back."""
    return [
        n
        for n in notes
        if any(
            (m := CLAIM.fullmatch(line.strip())) and int(m[1]) == number
            for line in n["body"].split("\n")
        )
    ]


def latest_events(notes, bug):
    """The filer's newest count, from its own comments, else the description's."""
    for n in sorted(notes, key=lambda n: n["created_at"], reverse=True):
        if n["author"] == FILER:
            if (count := triage.parse_count(n["body"])) is not None:
                return count
    return bug.events


@dataclass
class Verdict:
    number: int
    title: str
    reason: str | None
    bug: triage.Bug | None = None
    attempts: int = 0


def judge(issue, notes, prs, table, now):
    """Why an issue may not be picked, as a Verdict whose reason is None if it may."""
    number, labels = issue["number"], issue["labels"]

    def no(reason):
        return Verdict(number, issue["title"], reason)

    if issue["state"] != "open":
        return no("not open")
    if issue["author"] != FILER:
        return no("not filed by metrics-triage")
    if "type::bug" not in labels:
        return no("not type::bug")
    if "type::security" in labels:
        return no("type::security")
    if taken := [x for x in labels if x.startswith(("agent::", "status::"))]:
        return no(f"labelled {', '.join(sorted(taken))}")
    bug = triage.parse(issue.get("body") or "")
    if bug is None:
        return no("its header does not parse")
    if bug.project not in table:
        return no(f"project {bug.project} is not in triage.toml")
    events = latest_events(notes, bug)
    if events < MIN_EVENTS or bug.sessions < MIN_SESSIONS:
        return no(f"{events} events from {bug.sessions} sessions is under the bar")
    if now - when(issue["created_at"]) < MIN_AGE:
        return no("filed under 6h ago")
    for pr in prs:
        if pr["state"] == "open":
            return no(f"#{pr['number']} is open on {branch_prefix(number)}*")
        if pr["state"] == "merged":
            return no(f"#{pr['number']} on {branch_prefix(number)}* merged and the bug is back")
    attempts = len(claims(notes, number))
    if attempts >= MAX_ATTEMPTS:
        return no(f"tried {attempts} times")
    return Verdict(number, issue["title"], None, bug, attempts)


def runs_since(tracker, since):
    """Claims made after `since`, across every issue the loop could have claimed."""
    total = 0
    for issue in tracker.issues(labels=CLAIM_LABEL, state="all", updated_after=since):
        if issue["author"] != FILER:
            continue
        total += sum(
            1 for n in claims(tracker.notes(issue["number"]), issue["number"])
            if when(n["created_at"]) >= since
        )
    return total


def plan(tracker, table, now, per_pass=RUNS_PER_PASS, per_day=RUNS_PER_DAY):
    """Every open filed bug's verdict, and the ones this pass would claim."""
    verdicts = []
    for issue in tracker.issues(labels="type::bug", state="open"):
        notes = tracker.notes(issue["number"])
        prs = tracker.prs(branch_prefix(issue["number"]))
        verdicts.append(judge(issue, notes, prs, table, now))
    left = max(0, min(per_pass, per_day - runs_since(tracker, now - timedelta(days=1))))
    eligible = [v for v in verdicts if v.reason is None]
    eligible.sort(key=lambda v: (-v.bug.sessions, -v.bug.events, v.number))
    for v in eligible[left:]:
        v.reason = "eligible, but over the run cap"
    return verdicts, eligible[:left]


def flat(raw):
    """An issue as judge reads it."""
    return {
        "number": raw["number"],
        "title": raw["title"],
        "state": raw["state"],
        "author": (raw.get("user") or {}).get("id"),
        "labels": [label["name"] for label in raw.get("labels") or []],
        "body": raw.get("body") or "",
        "created_at": raw["created_at"],
        "updated_at": raw["updated_at"],
    }


class GitHub:
    """GitHub through `gh`, so the loop runs as whoever gh is signed in as.

    The repository is the one gh finds from the working directory, or GH_REPO.
    """

    base = "repos/{owner}/{repo}"

    def __init__(self):
        self._prs = None

    def run(self, argv, what):
        r = subprocess.run(argv, capture_output=True, text=True, check=False)
        if r.returncode != 0:
            raise RuntimeError(f"{what}: {(r.stderr or r.stdout).strip()[:300]}")
        return r.stdout

    def api(self, path, *args, paginate=False):
        argv = ["gh", "api", *(["--paginate"] if paginate else []), *args, path]
        text = self.run(argv, f"gh api {path}")
        if not paginate:
            return json.loads(text)
        # --paginate prints one JSON array per page, back to back.
        out, dec, at, text = [], json.JSONDecoder(), 0, text.strip()
        while at < len(text):
            page, at = dec.raw_decode(text, at)
            out += page
            while at < len(text) and text[at].isspace():
                at += 1
        return out

    def issues(self, labels, state, updated_after=None):
        q = {"labels": labels, "state": state, "per_page": 100}
        if updated_after:
            q["since"] = updated_after.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        found = self.api(f"{self.base}/issues?{urllib.parse.urlencode(q)}", paginate=True)
        # The issues endpoint lists pull requests too.
        issues = (flat(i) for i in found if "pull_request" not in i)
        return [i for i in issues if i["author"] == FILER]

    def notes(self, number):
        found = self.api(f"{self.base}/issues/{number}/comments?per_page=100", paginate=True)
        return [
            {"body": c["body"], "author": (c.get("user") or {}).get("id"), "created_at": c["created_at"]}
            for c in found
        ]

    def prs(self, prefix):
        """The pull requests whose branch starts with prefix, open, closed or merged."""
        if self._prs is None:
            # Search stops at 1,000 results; the pull request endpoint does not.
            found = self.api(
                f"{self.base}/pulls?state=all&sort=created&direction=asc&per_page=100",
                "--jq",
                f"map(select(.head.ref | startswith({json.dumps(BRANCH_ROOT)})) | "
                "{number, state, branch: .head.ref, merged: (.merged_at != null)})",
                paginate=True,
            )
            self._prs = [
                {"number": p["number"], "state": "merged" if p["merged"] else p["state"], "branch": p["branch"]}
                for p in found
            ]
        return [p for p in self._prs if p["branch"].startswith(prefix)]

    def claim(self, number, body):
        # The label is the lock other machines read; the comment counts the attempt.
        self.api(f"{self.base}/issues/{number}/labels", "-X", "POST", "-f", f"labels[]={CLAIM_LABEL}")
        self.api(f"{self.base}/issues/{number}/comments", "-X", "POST", "-f", f"body={body}")


def claim_note(v, host):
    return (
        f"{claim_marker(v.number, host, v.attempts + 1)}\n"
        f"Claimed by the triage loop, attempt {v.attempts + 1} of {MAX_ATTEMPTS}. "
        f"Its work goes on a `{branch_prefix(v.number)}<epoch>` branch."
    )


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--dry-run", action="store_true", help="print, claim nothing")
    p.add_argument("--spec", action="store_true", help="print each pick's spec")
    args = p.parse_args(argv)
    if not FILER:
        sys.exit("set KBVE_TRIAGE_FILER to the numeric id of the account that files metrics bugs")
    tracker, now = GitHub(), datetime.now(timezone.utc)
    verdicts, picks = plan(tracker, triage.table(), now)
    picked = {v.number for v in picks}
    for v in verdicts:
        verdict = "pick" if v.number in picked else f"skip: {v.reason}"
        print(f"#{v.number}\t{verdict}\t{v.title[:80]}")
    host = re.sub(r"[^\w-]", "-", socket.gethostname().split(".")[0]) or "unknown"
    for v in picks:
        if args.spec or args.dry_run:
            print(f"\n--- spec for #{v.number} ---\n{triage.spec(v.bug)}")
        if args.dry_run:
            print(f"would claim #{v.number}: label {CLAIM_LABEL} and comment\n{claim_note(v, host)}")
        else:
            tracker.claim(v.number, claim_note(v, host))
            print(f"claimed #{v.number}")


if __name__ == "__main__":
    main()
