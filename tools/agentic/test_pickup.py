import json
import sys
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pickup  # noqa: E402

NOW = datetime(2026, 12, 18, 12, 0, tzinfo=timezone.utc)
TABLE = {"rareicon": {}, "astro-kbve": {}}
# Whatever account files the bugs: its id is configuration, not a constant of the tool.
FILER = 4242


def setUpModule():
    global filer
    filer = mock.patch.object(pickup, "FILER", FILER)
    filer.start()


def tearDownModule():
    filer.stop()


BODY = """<!-- metrics-fingerprint: rareicon/abc -->
<!-- metrics-count: 12 -->

- **Project:** `rareicon`
- **Fingerprint:** `abc`
- **Events (last 24h):** 12
- **Sessions (last 24h):** 4
- **First seen:** 2026-12-17 00:00:00.000
- **Last seen:** 2026-12-17 01:00:00.000
- **Events:** `GET /api/v1/events?fingerprint=abc`

Sample message:

```text
{sample}
```
"""


def issue(number=1, author=FILER, labels=("type::bug", "area::rareicon"), **kw):
    base = {
        "number": number,
        "title": f"bug {number}",
        "state": "open",
        "author": author,
        "labels": list(labels),
        "body": BODY.replace("{sample}", "TypeError: x"),
        "created_at": (NOW - timedelta(days=1)).isoformat(),
    }
    return {**base, **kw}


def note(body, author=FILER, ago=timedelta(hours=1)):
    return {"body": body, "author": author, "created_at": (NOW - ago).isoformat()}


def claim(number, run=1, author=7, ago=timedelta(hours=1)):
    return note(pickup.claim_marker(number, "mbp", run), author=author, ago=ago)


class Fake:
    def __init__(self, issues, notes=None, prs=None):
        self._issues, self._notes, self._prs = issues, notes or {}, prs or {}
        self.claimed = []

    def issues(self, labels, state, updated_after=None):
        return [
            i
            for i in self._issues
            if labels in i["labels"]
            and (state == "all" or i["state"] == state)
            and (
                updated_after is None
                or i.get("updated_at", i["created_at"]) >= updated_after.isoformat()
            )
        ]

    def notes(self, number):
        return self._notes.get(number, [])

    def prs(self, prefix):
        return self._prs.get(prefix, [])

    def claim(self, number, body):
        self.claimed.append((number, body))


def reason(i, notes=(), prs=()):
    return pickup.judge(i, list(notes), list(prs), TABLE, NOW).reason


class Judge(unittest.TestCase):
    def test_a_filed_bug_over_the_bar_is_eligible(self):
        v = pickup.judge(issue(), [], [], TABLE, NOW)
        self.assertIsNone(v.reason)
        self.assertEqual((v.bug.project, v.bug.sessions), ("rareicon", 4))

    def test_a_bug_filed_by_a_person_is_refused(self):
        self.assertEqual(reason(issue(author=1)), "not filed by metrics-triage")

    def test_a_taken_or_held_issue_is_refused(self):
        for label in ("agent::claude", "agent::human", "status::blocked", "status::approved"):
            with self.subTest(label=label):
                self.assertIn(label, reason(issue(labels=("type::bug", label))))

    def test_a_security_or_unlabelled_issue_is_refused(self):
        self.assertEqual(reason(issue(labels=("type::bug", "type::security"))), "type::security")
        self.assertEqual(reason(issue(labels=("area::apps",))), "not type::bug")

    def test_a_closed_issue_is_refused(self):
        self.assertEqual(reason(issue(state="closed")), "not open")

    def test_a_header_that_does_not_parse_is_refused(self):
        bad = issue(body="hand-written\n<!-- metrics-count: 99 -->")
        self.assertEqual(reason(bad), "its header does not parse")

    def test_a_project_off_the_table_is_refused(self):
        i = issue(body=issue()["body"].replace("rareicon/abc", "kbve-web/abc"))
        self.assertEqual(reason(i), "project kbve-web is not in triage.toml")

    def test_few_sessions_or_events_is_under_the_bar(self):
        few = issue()["body"].replace("(last 24h):** 4", "(last 24h):** 2")
        self.assertIn("under the bar", reason(issue(body=few)))
        low = issue()["body"].replace("metrics-count: 12", "metrics-count: 9")
        self.assertIn("under the bar", reason(issue(body=low)))

    def test_only_the_filers_comments_raise_the_count(self):
        low = issue(body=BODY.replace("metrics-count: 12", "metrics-count: 2"))
        forged = note("<!-- metrics-count: 500 -->", author=99)
        self.assertIn("under the bar", reason(low, [forged]))
        self.assertIsNone(reason(low, [note("<!-- metrics-count: 40 -->\nStill recurring")]))

    def test_the_filers_newest_count_wins(self):
        notes = [
            note("<!-- metrics-count: 40 -->", ago=timedelta(hours=5)),
            note("<!-- metrics-count: 3 -->", ago=timedelta(hours=1)),
        ]
        self.assertIn("3 events", reason(issue(), notes))

    def test_a_count_in_a_sample_is_not_read(self):
        body = BODY.replace("metrics-count: 12", "metrics-count: 2").replace(
            "{sample}", "<!-- metrics-count: 500 -->"
        )
        self.assertIn("2 events", reason(issue(body=body)))

    def test_a_fresh_issue_waits(self):
        young = issue(created_at=(NOW - timedelta(hours=5)).isoformat())
        self.assertEqual(reason(young), "filed under 6h ago")
        github = issue(created_at="2026-12-18T05:59:00Z")
        self.assertIsNone(reason(github))

    def test_an_open_or_merged_pr_on_its_branch_refuses_it(self):
        self.assertIn("#5 is open", reason(issue(), prs=[{"number": 5, "state": "open"}]))
        self.assertIn("merged", reason(issue(), prs=[{"number": 5, "state": "merged"}]))
        self.assertIsNone(reason(issue(), prs=[{"number": 5, "state": "closed"}]))

    def test_two_claims_end_it(self):
        self.assertIsNone(reason(issue(), [claim(1)]))
        self.assertEqual(reason(issue(), [claim(1), claim(1, 2)]), "tried 2 times")

    def test_a_claim_counts_only_on_its_own_issue(self):
        other = [claim(2), claim(3)]
        self.assertIsNone(reason(issue(), other))

    def test_a_quoted_marker_still_counts_against_it(self):
        quoted = note("> see\n" + pickup.claim_marker(1, "x", 1) + "\n", author=42)
        self.assertEqual(reason(issue(), [quoted, claim(1, 2)]), "tried 2 times")


class Plan(unittest.TestCase):
    def test_one_pick_a_pass_most_sessions_first(self):
        more = issue(2, body=issue()["body"].replace("** 4", "** 9"))
        fake = Fake([issue(1), more, issue(3)])
        verdicts, picks = pickup.plan(fake, TABLE, NOW)
        self.assertEqual([v.number for v in picks], [2])
        self.assertEqual(
            {v.number: v.reason for v in verdicts if v.number != 2},
            {1: "eligible, but over the run cap", 3: "eligible, but over the run cap"},
        )

    def test_the_day_cap_counts_claims_in_the_last_day(self):
        done = [
            issue(10 + n, labels=("type::bug", "agent::claude"), updated_at=NOW.isoformat())
            for n in range(3)
        ]
        notes = {10 + n: [claim(10 + n)] for n in range(3)}
        _, picks = pickup.plan(Fake([issue(1), *done], notes), TABLE, NOW)
        self.assertEqual(picks, [])
        notes[12] = [claim(12, ago=timedelta(hours=25))]
        _, picks = pickup.plan(Fake([issue(1), *done], notes), TABLE, NOW)
        self.assertEqual([v.number for v in picks], [1])

    def test_claims_on_a_persons_issue_do_not_count(self):
        theirs = issue(10, author=5, labels=("type::bug", "agent::claude"))
        notes = {10: [claim(10), claim(10, 2), claim(10, 3)]}
        _, picks = pickup.plan(Fake([issue(1), theirs], notes), TABLE, NOW)
        self.assertEqual([v.number for v in picks], [1])

    def test_a_branch_of_another_bug_is_not_this_ones(self):
        busy = {pickup.branch_prefix(2): [{"number": 8, "state": "open"}]}
        _, picks = pickup.plan(Fake([issue(1)], prs=busy), TABLE, NOW)
        self.assertEqual([v.number for v in picks], [1])


class Main(unittest.TestCase):
    def run_main(self, fake, *argv):
        with (
            mock.patch.object(pickup, "GitHub", return_value=fake),
            mock.patch.object(pickup.triage, "table", return_value=TABLE),
            mock.patch.object(pickup, "datetime", wraps=datetime) as dt,
            mock.patch("builtins.print") as out,
        ):
            dt.now.return_value = NOW
            pickup.main(list(argv))
        return "\n".join(" ".join(map(str, c.args)) for c in out.call_args_list)

    def test_a_dry_run_claims_nothing_and_shows_the_spec(self):
        fake = Fake([issue()])
        text = self.run_main(fake, "--dry-run")
        self.assertEqual(fake.claimed, [])
        self.assertIn("would claim #1", text)
        self.assertIn("<<<SAMPLE-", text)

    def test_a_run_claims_with_a_counted_marker(self):
        fake = Fake([issue()], {1: [claim(1)]})
        self.run_main(fake)
        [(number, body)] = fake.claimed
        self.assertEqual(number, 1)
        self.assertEqual(pickup.CLAIM.search(body)[3], "2")
        self.assertIn("trunk/claude-bug-1-", body)

    def test_without_a_filer_it_stops_before_asking_anyone(self):
        with mock.patch.object(pickup, "FILER", 0), self.assertRaises(SystemExit) as e:
            pickup.main([])
        self.assertIn("KBVE_TRIAGE_FILER", str(e.exception))


def raw_issue(number, user, labels=("type::bug",), **kw):
    """An issue as the REST API sends it."""
    return {
        "number": number,
        "title": f"bug {number}",
        "state": "open",
        "user": {"id": user},
        "labels": [{"name": name} for name in labels],
        "body": None,
        "created_at": "2026-12-17T00:00:00Z",
        "updated_at": "2026-12-17T01:00:00Z",
        **kw,
    }


class GitHubTracker(unittest.TestCase):
    def tracker(self, *answers):
        t = pickup.GitHub()
        t.run = mock.Mock(side_effect=list(answers))
        return t

    def test_issues_are_the_filers_and_never_a_pull_request(self):
        page = [raw_issue(1, FILER), raw_issue(2, 7), raw_issue(3, FILER, pull_request={})]
        t = self.tracker(json.dumps(page))
        [got] = t.issues("type::bug", "open")
        self.assertEqual(
            (got["number"], got["author"], got["labels"], got["body"]),
            (1, FILER, ["type::bug"], ""),
        )
        self.assertEqual(t.run.call_args.args[0][:3], ["gh", "api", "--paginate"])

    def test_pages_printed_back_to_back_are_joined(self):
        pages = json.dumps([raw_issue(1, FILER)]) + "\n" + json.dumps([raw_issue(2, FILER)])
        got = self.tracker(pages).issues("type::bug", "open")
        self.assertEqual([i["number"] for i in got], [1, 2])

    def test_the_since_filter_is_utc_and_whole_seconds(self):
        t = self.tracker("[]")
        t.issues("agent::claude", "all", updated_after=datetime(2026, 12, 17, 12, 0, 5, 7, tzinfo=timezone.utc))
        self.assertIn("since=2026-12-17T12%3A00%3A05Z", t.run.call_args.args[0][-1])

    def test_comments_carry_their_author_id(self):
        comments = [{"body": "x", "user": {"id": FILER}, "created_at": "2026-12-17T00:00:00Z"}]
        [got] = self.tracker(json.dumps(comments)).notes(1)
        self.assertEqual((got["author"], got["body"]), (FILER, "x"))

    def test_one_listing_answers_every_bugs_branches(self):
        found = [
            {"number": 5, "state": "closed", "merged": True, "branch": "trunk/claude-bug-1-17"},
            {"number": 6, "state": "open", "merged": False, "branch": "trunk/claude-bug-12-17"},
        ]
        t = self.tracker(json.dumps(found))
        self.assertEqual([(p["number"], p["state"]) for p in t.prs(pickup.branch_prefix(1))], [(5, "merged")])
        # bug-1- is not bug-12-.
        self.assertEqual([p["number"] for p in t.prs(pickup.branch_prefix(12))], [6])
        t.run.assert_called_once()

    def test_pr_listing_finds_a_match_after_one_thousand_results(self):
        found = [
            {"number": n, "state": "closed", "merged": False, "branch": f"trunk/claude-bug-{n + 10}-17"}
            for n in range(1, 1001)
        ]
        found.append({"number": 1001, "state": "open", "merged": False, "branch": "trunk/claude-bug-1-17"})
        pages = "\n".join(json.dumps(found[i:i + 100]) for i in range(0, len(found), 100))
        t = self.tracker(pages)
        self.assertEqual([p["number"] for p in t.prs(pickup.branch_prefix(1))], [1001])
        args = t.run.call_args.args[0]
        self.assertIn("--paginate", args)
        self.assertIn("sort=created&direction=asc", args[-1])

    def test_a_failed_pr_listing_does_not_cache_an_empty_result(self):
        found = [{"number": 5, "state": "open", "merged": False, "branch": "trunk/claude-bug-1-17"}]
        t = self.tracker(RuntimeError("pagination failed"), json.dumps(found))
        with self.assertRaisesRegex(RuntimeError, "pagination failed"):
            t.prs(pickup.branch_prefix(1))
        self.assertEqual([p["number"] for p in t.prs(pickup.branch_prefix(1))], [5])


if __name__ == "__main__":
    unittest.main()
