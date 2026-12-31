import contextlib
import json
import os
import sys
import tempfile
import unittest
import unittest.mock
import urllib.error
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import feeds  # noqa: E402


class Platform(unittest.TestCase):
    ROWS = (
        {"name": "a", "current": "1.0.0", "latest": "2.0.0", "behind": "major", "patch": "1.0.4", "assumed": True},
        {"name": "b", "current": "1.0.0", "latest": "1.0.0", "behind": "", "patch": "", "assumed": False},
        {"name": "c", "current": "-", "latest": "-", "behind": "?", "patch": "", "assumed": False},
    )

    def built(self, rows):
        with unittest.mock.patch.object(feeds, "run", lambda *a, **k: json.dumps(rows)), unittest.mock.patch.object(
            feeds, "need"
        ):
            return feeds.build_platform()

    def test_a_mostly_unread_answer_is_not_written(self):
        with self.assertRaises(feeds.FeedError):
            self.built([*self.ROWS])
        with self.assertRaises(feeds.FeedError):
            self.built([])
        self.assertEqual(self.built([*self.ROWS[:2]] * 2 + [self.ROWS[2]])["unread"], ["c"])

    def test_counts_and_names_what_could_not_be_read(self):
        out = feeds.transform_platform(self.ROWS)
        self.assertEqual((out["total"], out["behind"], out["unread"]), (2, {"major": 1, "minor": 0, "patch": 0}, ["c"]))
        self.assertEqual(out["items"][0], {"name": "a", "current": "1.0.0", "latest": "2.0.0", "behind": "major", "patch": "1.0.4", "assumed": True})
        self.assertIsNone(out["items"][1]["behind"])


class IncompletePins(unittest.TestCase):
    def test_a_refused_watch_keeps_the_last_platform_feed(self):
        refused = unittest.mock.Mock(returncode=1, stdout="", stderr="2 configured pins cannot be read")
        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.object(
            feeds.subprocess, "run", return_value=refused
        ) as run, unittest.mock.patch.object(feeds, "OUT", feeds.OUT):
            last = Path(d) / "platform.json"
            last.write_bytes(b'{"last":"week"}\n')
            self.assertEqual(feeds.main(["platform", "--out", d]), 1)
            self.assertEqual(last.read_bytes(), b'{"last":"week"}\n')
            self.assertEqual(
                run.call_args.args[0][-3:], ["tools/release-watch/watch.py", "--json", "--require-complete"]
            )


class OneFeedFailing(unittest.TestCase):
    def test_the_rest_are_written_and_the_run_is_red(self):
        def broken():
            raise TypeError("no")

        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.dict(
            feeds.BUILDERS, {"deps": broken, "security": lambda: {"x": 1}}
        ), unittest.mock.patch.object(feeds, "OUT", feeds.OUT):
            self.assertEqual(feeds.main(["deps", "security", "--out", d]), 1)
            self.assertEqual([p.name for p in Path(d).iterdir()], ["security.json"])
            self.assertEqual(feeds.main(["security", "--out", d]), 0)

    def test_a_write_that_fails_leaves_nothing_behind(self):
        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.object(feeds, "OUT", Path(d)):
            with unittest.mock.patch.object(Path, "replace", side_effect=OSError), self.assertRaises(OSError):
                feeds.write_feed("x", {})
            self.assertEqual(list(Path(d).iterdir()), [])



class Deps(unittest.TestCase):
    def test_node_flags_majors_and_skips_unresolved(self):
        out = feeds.transform_node(
            {
                "b": {"current": "1.2.0", "latest": "2.0.0", "wanted": "1.2.1", "dependencyType": "devDependencies"},
                "a": {"current": "1.2.0", "latest": "1.3.0"},
                "c": {"latest": "1.0.0"},
            }
        )
        self.assertEqual([i["name"] for i in out["items"]], ["a", "b"])
        self.assertEqual((out["count"], out["major"]), (2, 1))
        self.assertEqual(out["items"][0]["type"], "dependencies")
        self.assertEqual(out["items"][0]["wanted"], "1.2.0")

    def test_rust_keeps_oldest_in_use_and_skips_unknown_or_current(self):
        out = feeds.transform_rust(
            {"serde": {"1.0.1", "1.0.0"}, "zvariant": {"3.5.0"}, "same": {"1.0.0"}, "gone": {"1.0.0"}, "ahead": {"2.0.0"}},
            {"serde": "1.0.9", "zvariant": "4.2.0", "same": "1.0.0", "gone": None, "ahead": "1.9.0"},
        )
        self.assertEqual(
            out["items"],
            [
                {"name": "serde", "current": "1.0.0", "latest": "1.0.9", "major": False, "bump": "patch", "breaking": False, "dependents": []},
                {"name": "zvariant", "current": "3.5.0", "latest": "4.2.0", "major": True, "bump": "major", "breaking": True, "dependents": []},
            ],
        )
        self.assertEqual((out["count"], out["major"], out["breaking"]), (2, 1, 1))

    def test_breaking_follows_the_caret_rule_below_one(self):
        self.assertTrue(feeds.is_breaking("0.14.2", "0.15.0"))
        self.assertFalse(feeds.is_breaking("0.14.2", "0.14.9"))
        self.assertTrue(feeds.is_breaking("0.0.3", "0.0.4"))
        self.assertFalse(feeds.is_breaking("1.2.0", "1.9.0"))
        self.assertTrue(feeds.is_breaking("1.2.0", "2.0.0"))
        self.assertEqual(feeds.bump("0.14.2", "0.15.0"), "minor")
        self.assertEqual(feeds.bump("2.0.16+zstd.1.5.7", "2.1.0+zstd.1.5.7"), "minor")

    def test_node_carries_dependents_and_deprecation(self):
        root = feeds.ROOT
        out = feeds.transform_node(
            {
                "x": {
                    "current": "0.3.0",
                    "latest": "0.4.0",
                    "isDeprecated": True,
                    "dependentPackages": [
                        {"name": "@kbve/b", "location": str(root / "apps/b")},
                        {"name": "@kbve/a", "location": str(root / "packages/a")},
                    ],
                }
            }
        )
        item = out["items"][0]
        self.assertEqual(item["dependents"], ["apps/b", "packages/a"])
        self.assertTrue(item["deprecated"])
        self.assertEqual((item["major"], item["breaking"], out["breaking"]), (False, True, 1))

    def test_outdated_survives_the_agent_notice(self):
        raw = '{"type":"message","message":"Detected an AI agent environment"}\n{\n  "a": {"current": "1.0.0"}\n}'
        self.assertEqual(feeds.parse_outdated(raw), {"a": {"current": "1.0.0"}})
        self.assertEqual(feeds.parse_outdated("{}\n"), {})

    def test_a_failed_outdated_is_not_nothing_outdated(self):
        for raw in ("", "Error: offline", '{"error": {"code": "ERR_PNPM_X", "message": "m"}}', "[]"):
            with self.subTest(raw), self.assertRaises(feeds.FeedError):
                feeds.parse_outdated(raw)

    def test_sparse_index_paths(self):
        self.assertEqual(feeds.sparse_path("a"), "1/a")
        self.assertEqual(feeds.sparse_path("io"), "2/io")
        self.assertEqual(feeds.sparse_path("log"), "3/l/log")
        self.assertEqual(feeds.sparse_path("Serde"), "se/rd/serde")

    def test_latest_ignores_yanked_and_prerelease(self):
        text = "\n".join(
            json.dumps(v)
            for v in [
                {"vers": "1.0.9", "yanked": False},
                {"vers": "1.0.10", "yanked": False},
                {"vers": "1.0.11", "yanked": True},
                {"vers": "2.0.0-rc.1", "yanked": False},
            ]
        )
        self.assertEqual(feeds.latest_stable(text), "1.0.10")

    def test_direct_deps_only_from_members_and_registry(self):
        meta = {
            "workspace_members": ["m"],
            "packages": [
                {"id": "m", "name": "m", "version": "0.1.0", "source": None, "manifest_path": str(feeds.ROOT / "crates/m/Cargo.toml")},
                {"id": "s", "name": "serde", "version": "1.0.0", "source": "registry+https://x"},
                {"id": "l", "name": "local", "version": "0.1.0", "source": None},
                {"id": "t", "name": "transitive", "version": "1.0.0", "source": "registry+https://x"},
            ],
            "resolve": {
                "nodes": [
                    {"id": "m", "deps": [{"pkg": "s"}, {"pkg": "l"}]},
                    {"id": "s", "deps": [{"pkg": "t"}]},
                ]
            },
        }
        self.assertEqual(feeds.direct_registry_deps(meta), {"serde": {"1.0.0"}})
        self.assertEqual(feeds.registry_dependents(meta), {"serde": {"crates/m"}})


class Releases(unittest.TestCase):
    def test_classify(self):
        c = feeds.classify
        self.assertEqual(c(None, "1.0.0", 0), "no-version")
        self.assertEqual(c("1.0.0", None, None), "never-released")
        self.assertEqual(c("0.1.11", "0.1.10", 5), "tag-pending")
        self.assertEqual(c("0.1.9", "0.1.10", 0), "manifest-behind")
        self.assertEqual(c("0.1.10", "0.1.10", 2), "changes-unreleased")
        self.assertEqual(c("0.1.10", "0.1.10", 0), "current")
        self.assertEqual(c("0.1.9", "0.1.10", 0), "manifest-behind")

    def test_version_compare_is_numeric_not_lexical(self):
        self.assertEqual(feeds.classify("0.1.10", "0.1.9", 0), "tag-pending")

    def test_tag_versions_pick_the_highest_for_known_names_only(self):
        tags = ["edge-v0.1.9", "edge-v0.1.10", "edge@0.1.2", "other-v1.0.0", "edge-v0.2.0-rc.1"]
        got = feeds.tag_versions(tags, {"edge"})
        self.assertEqual(got, {"edge": ("0.2.0-rc.1", "edge-v0.2.0-rc.1")})
        self.assertEqual(feeds.tag_versions(["edge-v0.1.9", "edge-v0.1.10"], {"edge"})["edge"][0], "0.1.10")

    def test_rows_sort_by_state_then_name_and_summaries_add_up(self):
        entries = [
            {"project": "b", "lanes": ["docker"], "manifest": "1.0.0", "released": None, "commits_since": None},
            {"project": "a", "lanes": ["docker", "ue5-server"], "manifest": "1.0.1", "released": "1.0.0", "commits_since": 3},
            {"project": "c", "lanes": ["crates"], "manifest": "1.0.0", "released": "1.0.0", "commits_since": 0},
            {"project": "d", "lanes": ["crates"], "manifest": "1.0.0", "released": "1.0.0", "commits_since": 1},
        ]
        rows = feeds.build_rows(entries)
        self.assertEqual([r["project"] for r in rows], ["a", "d", "b", "c"])
        self.assertIsNone(rows[2]["commits_since"])
        s = feeds.summarize_releases(rows)
        self.assertEqual(s["total"], 4)
        self.assertEqual(s["waiting"], 2)
        self.assertEqual(sum(s["summary"].values()), 4)
        self.assertEqual(s["lanes"]["docker"], {"total": 2, "waiting": 1})
        self.assertEqual(s["lanes"]["crates"], {"total": 2, "waiting": 1})
        self.assertEqual(list(s["summary"]), feeds.STATES)

    def test_no_projects_is_not_an_empty_feed(self):
        answers = {"moon": '{"projects": []}', "git": ""}
        with unittest.mock.patch.object(feeds, "need"), unittest.mock.patch.object(
            feeds, "run", lambda cmd, **_: answers[cmd[0]]
        ), self.assertRaises(feeds.FeedError):
            feeds.build_releases()

    def test_frontmatter_reads_scalars_and_lists(self):
        text = '---\ntitle: X\napp_name: edge\nversion: "0.1.55"\ndeployment_yamls:\n    - a.yaml\n    - b.yaml\ntags:\n    - docker\n---\nbody: not me\n'
        fm = feeds.frontmatter(text)
        self.assertEqual(fm["version"], "0.1.55")
        self.assertEqual(fm["deployment_yamls"], ["a.yaml", "b.yaml"])
        self.assertNotIn("body", fm)


class Contract(unittest.TestCase):
    def test_timestamp_is_real_utc(self):
        self.assertRegex(feeds.now_utc(), r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")


class Security(unittest.TestCase):
    def test_cvss_scores_match_the_published_examples(self):
        self.assertEqual(feeds.cvss3_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"), 9.8)
        self.assertEqual(feeds.cvss3_score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:C/C:H/I:H/A:H"), 10.0)
        self.assertEqual(feeds.cvss3_score("CVSS:3.1/AV:L/AC:L/PR:N/UI:R/S:U/C:N/I:N/A:N"), 0.0)
        self.assertIsNone(feeds.cvss3_score("CVSS:4.0/AV:N"))
        self.assertIsNone(feeds.cvss3_score(None))

    def test_score_bands(self):
        self.assertEqual([feeds.severity_from_score(s) for s in (9.8, 7.0, 4.0, 3.9, 0.0)], ["critical", "high", "medium", "low", "info"])

    def test_npm_maps_moderate_and_splits_versions(self):
        out = feeds.transform_npm_audit(
            {
                "advisories": {
                    "1": {"id": 1, "title": "t", "module_name": "uuid", "severity": "moderate", "url": "u", "patched_versions": ">=8.3.2", "findings": [{"version": "7.0.3"}, {"version": "8.0.0"}, {"version": "7.0.3"}]},
                    "2": {"id": 2, "title": "c", "module_name": "tar", "severity": "critical", "url": "v", "findings": [{"version": "6.0.0"}]},
                }
            }
        )
        self.assertEqual(out["total"], 3)
        self.assertEqual(out["severities"]["medium"], 2)
        self.assertEqual(out["advisories"][0]["package"], "tar")
        self.assertEqual(set(out["advisories"][0]), {"id", "title", "severity", "package", "url", "version"})
        self.assertEqual(out["advisories"][1]["fix"], ">=8.3.2")

    def test_cargo_rates_by_cvss_defaults_to_medium_and_warnings_are_info(self):
        adv = lambda i, cvss: {"id": i, "title": i, "cvss": cvss, "url": None}
        audit = {
            "vulnerabilities": {
                "list": [
                    {"advisory": adv("A", "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"), "package": {"name": "a", "version": "1.0.0"}, "versions": {"patched": [">=1.2.0", "^0.9.4"]}},
                    {"advisory": adv("B", None), "package": {"name": "b", "version": "1.0.0"}},
                ]
            },
            "warnings": {
                "unmaintained": [{"advisory": adv("C", None), "package": {"name": "c", "version": "1.0.0"}}],
                "yanked": [{"advisory": None, "package": {"name": "d", "version": "2.0.0"}}],
            },
        }
        out = feeds.transform_cargo_audit(audit)
        self.assertEqual(out["severities"], {"critical": 1, "high": 0, "medium": 1, "low": 0, "info": 2})
        self.assertEqual(out["advisories"][-1]["id"], "yanked:d@2.0.0")
        self.assertEqual(out["advisories"][0]["fix"], ">=1.2.0 or ^0.9.4")
        self.assertEqual(out["advisories"][0]["url"], "")
        self.assertEqual(out["advisories"][-1]["kind"], "yanked")
        self.assertNotIn("fix", out["advisories"][-1])

    def test_ignore_lists_carry_reasons_and_drop_their_rows(self):
        toml = 'ignore = [\n    "RUSTSEC-1", # u8 only (#357)\n]\n'
        yaml = "auditConfig:\n    ignoreGhsas:\n        - GHSA-ab-cd # frames from Discord (#357)\n"
        cargo_ok = feeds.ignore_list(toml, "audit.toml", ["RUSTSEC-1"])
        npm_ok = feeds.ignore_list(yaml, "pnpm-workspace.yaml")
        self.assertEqual(cargo_ok, [{"id": "RUSTSEC-1", "reason": "u8 only (#357)"}])
        self.assertEqual(npm_ok, [{"id": "GHSA-ab-cd", "reason": "frames from Discord (#357)"}])
        with self.assertRaises(feeds.FeedError):
            feeds.ignore_list('ignore = ["RUSTSEC-2"]\n', "audit.toml", ["RUSTSEC-2"])
        cargo = feeds.transform_cargo_audit(
            {"vulnerabilities": {"list": [{"advisory": {"id": "RUSTSEC-1", "title": "t"}, "package": {"name": "ringbuf", "version": "0.4.8"}}]}, "warnings": {}},
            cargo_ok,
        )
        npm = feeds.transform_npm_audit(
            {"advisories": {"1": {"id": 1, "github_advisory_id": "GHSA-ab-cd", "title": "z", "module_name": "zod", "severity": "high", "findings": [{"version": "3.25.76"}]}}},
            npm_ok,
        )
        self.assertEqual((cargo["total"], npm["total"]), (0, 0))
        self.assertEqual(cargo["accepted"], len(cargo_ok))
        self.assertEqual(npm["accepted"], len(npm_ok))


class AuditThatFailed(unittest.TestCase):
    NPM = {"advisories": {}, "metadata": {"totalDependencies": 9}}
    CARGO = {"vulnerabilities": {"list": []}, "warnings": {}, "lockfile": {"dependency-count": 9}}

    def written(self, npm, cargo):
        """The security feed left in a directory that held last week's."""
        text = lambda a: a if isinstance(a, str) else json.dumps(a)
        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.object(feeds, "OUT", feeds.OUT), unittest.mock.patch.object(
            feeds, "need"
        ), unittest.mock.patch.object(feeds, "run", lambda cmd, **_: text(npm if cmd[0] == "pnpm" else cargo)):
            old = Path(d, "security.json")
            old.write_text('"last week"')
            code = feeds.main(["security", "--out", d])
            return code, json.loads(old.read_text())

    def test_a_clean_audit_is_written_as_zero(self):
        code, feed = self.written(self.NPM, self.CARGO)
        self.assertEqual((code, set(feed["summary"].values())), (0, {0}))

    def test_a_failed_audit_leaves_the_old_file(self):
        error = {"error": {"code": "ERR_PNPM_AUDIT_BAD_RESPONSE", "message": "m"}}
        without = lambda a, key: {k: v for k, v in a.items() if k != key}
        npm = ["", "{}", "not json", "[]", error, {**self.NPM, **error}, without(self.NPM, "advisories"),
               {**self.NPM, "advisories": None}, {**self.NPM, "metadata": {"totalDependencies": 0}},
               {**self.NPM, "advisories": {"1": {"id": 1, "title": "t", "module_name": "m", "severity": "critical", "findings": []}}}]
        cargo = ["", "{}", "not json", error, *(without(self.CARGO, k) for k in self.CARGO),
                 {**self.CARGO, "vulnerabilities": {}}, {**self.CARGO, "lockfile": {"dependency-count": 0}}]
        for answers in [(a, self.CARGO) for a in npm] + [(self.NPM, a) for a in cargo]:
            with self.subTest(answers):
                self.assertEqual(self.written(*answers), (1, "last week"))


class IgnoreFiles(unittest.TestCase):
    NPM = {
        "advisories": {"1": {"id": 1, "github_advisory_id": "GHSA-ab-cd", "title": "z", "module_name": "zod", "severity": "high", "findings": [{"version": "3.25.76"}]}},
        "metadata": {"totalDependencies": 9},
    }
    CARGO = {
        "vulnerabilities": {"list": [{"advisory": {"id": "RUSTSEC-1", "title": "t"}, "package": {"name": "ringbuf", "version": "0.4.8"}}]},
        "warnings": {},
        "lockfile": {"dependency-count": 9},
    }

    def built(self, files):
        """The security feed of a tree that holds only these files."""
        with tempfile.TemporaryDirectory() as d, unittest.mock.patch.object(feeds, "ROOT", Path(d)), unittest.mock.patch.object(
            feeds, "need"
        ), unittest.mock.patch.object(feeds, "run", lambda cmd, **_: json.dumps(self.NPM if cmd[0] == "pnpm" else self.CARGO)):
            for name, text in files.items():
                Path(d, name).parent.mkdir(parents=True, exist_ok=True)
                Path(d, name).write_text(text)
            return feeds.build_security()

    def test_a_tree_without_ignore_lists_accepts_nothing(self):
        out = self.built({})
        self.assertEqual([e["accepted"] for e in out["ecosystems"].values()], [0, 0])
        self.assertEqual((out["summary"]["high"], out["summary"]["medium"]), (1, 1))

    def test_an_accepted_advisory_is_counted_and_not_named(self):
        out = self.built(
            {
                "pnpm-workspace.yaml": "auditConfig:\n    ignoreGhsas:\n        - GHSA-ab-cd # frames from Discord (#357)\n",
                ".cargo/audit.toml": '[advisories]\nignore = [\n    "RUSTSEC-1", # u8 only (#357)\n]\n',
            }
        )
        self.assertEqual([e["accepted"] for e in out["ecosystems"].values()], [1, 1])
        self.assertEqual(set(out["summary"].values()), {0})
        self.assertNotIn("GHSA-ab-cd", json.dumps(out))
        self.assertNotIn("RUSTSEC-1", json.dumps(out))


def wf(i, name, conclusion, sha, created, updated, event="push", branch="dev"):
    """A workflow run as the Actions API lists it."""
    return {
        "id": i, "name": name, "conclusion": conclusion, "head_sha": sha, "created_at": created, "run_started_at": created,
        "updated_at": updated, "event": event, "head_branch": branch, "html_url": f"https://x/runs/{i}",
    }


class CiHealth(unittest.TestCase):
    NOW = feeds.parse_ts("2026-11-06T12:00:00Z")

    def test_totals_buckets_flaky_and_duration(self):
        runs = [
            wf(1, "CI", "failure", "a", "2026-11-06T10:00:00Z", "2026-11-06T10:10:00Z"),
            wf(2, "CI", "success", "a", "2026-11-06T10:20:00Z", "2026-11-06T10:40:00Z"),
            wf(3, "CI", "cancelled", "b", "2026-11-05T10:00:00Z", "2026-11-05T10:01:00Z"),
            wf(4, "CI", "neutral", "c", "2026-11-04T10:00:00Z", "2026-11-04T10:01:00Z"),
            wf(5, "CI", "success", "old", "2026-10-01T10:00:00Z", "2026-10-01T10:01:00Z"),
        ]
        out = feeds.transform_ci(runs, self.NOW)
        t = out["totals"]
        self.assertEqual((t["runs"], t["success"], t["failure"], t["cancelled"], t["other"]), (4, 1, 1, 1, 1))
        self.assertEqual(t["flaky"], 1)
        self.assertEqual(t["success_rate"], 50.0)
        self.assertEqual(t["avg_duration_s"], 900)
        self.assertEqual(out["window"], {"days": 7, "since": "2026-10-30"})
        self.assertEqual(out["totals_24h"]["runs"], 2)

    def test_workflows_are_the_rows_and_a_failure_names_its_run_only(self):
        runs = [
            wf(1, "lint", "failure", "a", "2026-11-06T09:00:00Z", "2026-11-06T09:05:00Z", "pull_request", "feat"),
            wf(2, "test", "success", "a", "2026-11-06T09:40:00Z", "2026-11-06T09:45:00Z"),
            wf(3, "test", "timed_out", "b", "2026-11-06T09:50:00Z", "2026-11-06T10:20:00Z", branch=None),
            wf(4, "test", None, "c", "2026-11-06T11:00:00Z", "2026-11-06T11:00:00Z"),
        ]
        out = feeds.transform_ci(runs, self.NOW)
        self.assertEqual(
            out["recent_failures"],
            [
                {"name": "test", "branch": "unknown", "event": "push", "url": "https://x/runs/3", "finished_at": "2026-11-06T10:20:00Z"},
                {"name": "lint", "branch": "feat", "event": "pull_request", "url": "https://x/runs/1", "finished_at": "2026-11-06T09:05:00Z"},
            ],
        )
        rows = {w["name"]: w for w in out["workflows"]}
        self.assertEqual([w["name"] for w in out["workflows"]], ["test", "lint"])
        self.assertEqual({k: rows["test"][k] for k in ("runs", "success", "failure", "other")}, {"runs": 3, "success": 1, "failure": 1, "other": 1})
        # lint failed on a commit that test passed on: two workflows, not a flaky one.
        self.assertEqual((out["totals"]["flaky"], rows["test"]["flaky"], rows["lint"]["flaky"]), (0, 0, 0))

    def test_empty_window_has_no_division(self):
        out = feeds.transform_ci([], self.NOW)
        self.assertEqual(out["totals"]["success_rate"], 0.0)
        self.assertEqual(out["workflows"], [])

    def test_the_window_is_asked_a_day_at_a_time_and_a_capped_day_is_refused(self):
        asked = []

        def page(path, params):
            asked.append(params["created"])
            return {"workflow_runs": []}

        with unittest.mock.patch.object(feeds, "gh_page", page):
            feeds.build_ci_health()
        self.assertEqual(len(set(asked)), feeds.WINDOW_DAYS + 1)

        full = lambda path, params: {"workflow_runs": [{}] * 100 if params["page"] <= feeds.RUNS_CAP // 100 else []}
        with unittest.mock.patch.object(feeds, "gh_page", full), self.assertRaisesRegex(feeds.FeedError, "more workflow runs"):
            feeds.build_ci_health()


class Activity(unittest.TestCase):
    NOW = feeds.parse_ts("2026-11-06T12:00:00Z")

    def test_leaderboard_prs_and_issues(self):
        def commit(n, login):
            return {
                "sha": n * 40,
                "html_url": "u",
                "author": {"login": login} if login else None,
                "commit": {"message": f"{n}\n\nbody", "author": {"name": "A Person"}, "committer": {"date": "2026-11-06T01:00:00Z"}},
            }

        pr = lambda number, title, merged: {"number": number, "title": title, "user": {"login": "u"}, "html_url": "w", "merged_at": merged}
        out = feeds.transform_activity(
            [commit("1", "a"), commit("2", "b"), commit("3", "b"), commit("4", None)],
            [pr(5, "new", "2026-11-05T00:00:00Z"), pr(4, "stale", "2026-10-01T00:00:00Z"), pr(3, "closed unmerged", None)],
            [
                {"created_at": "2026-11-05T00:00:00Z", "closed_at": None},
                {"created_at": "2026-09-01T00:00:00Z", "closed_at": "2026-11-05T00:00:00Z"},
            ],
            self.NOW,
        )
        self.assertEqual(
            out["commits"]["leaderboard"],
            [{"author": "b", "commits": 2}, {"author": "a", "commits": 1}, {"author": "unknown", "commits": 1}],
        )
        self.assertEqual(out["commits"]["authors"], 3)
        self.assertEqual(
            out["commits"]["recent"][0], {"sha": "1111111", "author": "a", "message": "1", "url": "u", "date": "2026-11-06T01:00:00Z"}
        )
        # Only the login a public profile shows is published, never the name a commit was written under.
        self.assertNotIn("A Person", json.dumps(out))
        self.assertEqual(out["pull_requests"]["merged"], 1)
        self.assertEqual(out["pull_requests"]["recent"], [{"number": 5, "title": "new", "user": "u", "url": "w"}])
        self.assertEqual(out["issues"], {"opened": 1, "closed": 1})

    def test_the_issue_listing_drops_the_pull_requests_it_also_holds(self):
        seen = {}

        def page(path, params):
            seen[path] = seen.get(path, 0) + 1
            if path == "issues":
                return [{"created_at": "2999-01-01T00:00:00Z", "closed_at": None}, {"created_at": "2999-01-01T00:00:00Z", "pull_request": {}}]
            return []

        with unittest.mock.patch.object(feeds, "gh_page", page):
            self.assertEqual(feeds.build_activity()["issues"], {"opened": 1, "closed": 0})
        self.assertEqual(set(seen), {"commits", "pulls", "issues"})


class GitHubThatFailed(unittest.TestCase):
    def test_an_object_or_no_issue_at_all_is_refused(self):
        # The last answer lists a pull request only, which is not an issue.
        for answer in ({}, {"message": "x"}, [], [{"number": 1, "pull_request": {}}]):
            with self.subTest(answer), unittest.mock.patch.object(feeds, "gh_page", lambda *_: answer), self.assertRaises(
                feeds.FeedError
            ):
                feeds.build_kanban()


@contextlib.contextmanager
def environment(**values):
    """os.environ without the GitHub variables the client reads, plus these."""
    with unittest.mock.patch.dict(os.environ):
        for name in ("GH_TOKEN", "GITHUB_TOKEN", "GITHUB_REPOSITORY"):
            os.environ.pop(name, None)
        os.environ.update(values)
        yield


class GitHubClient(unittest.TestCase):
    def test_the_repository_is_owner_slash_name(self):
        with environment(GITHUB_REPOSITORY="o/r.x-y"):
            self.assertEqual(feeds.github_repo(), "o/r.x-y")
        with environment():
            self.assertEqual(feeds.github_repo(), feeds.GITHUB_REPO)
        for bad in ("o", "o/r/x", "o/r?x=1", "../r"):
            with self.subTest(bad), environment(GITHUB_REPOSITORY=bad), self.assertRaises(feeds.FeedError):
                feeds.github_repo()

    def test_a_token_is_sent_and_a_refusal_with_one_is_not_retried_through_gh(self):
        sent = []

        def refuse(request, timeout):
            sent.append(request)
            raise urllib.error.HTTPError(request.full_url, 403, "no", {}, None)

        with environment(GH_TOKEN="s3cret"), unittest.mock.patch.object(feeds.urllib.request, "urlopen", refuse), unittest.mock.patch.object(
            feeds, "run"
        ) as gh, self.assertRaises(feeds.FeedError) as caught:
            feeds.gh_page("issues", {"state": "all"})
        self.assertEqual(sent[0].get_header("Authorization"), "Bearer s3cret")
        self.assertEqual(sent[0].full_url, f"{feeds.GITHUB_API}/repos/{feeds.GITHUB_REPO}/issues?state=all")
        self.assertNotIn("s3cret", str(caught.exception))
        gh.assert_not_called()

    def test_an_anonymous_refusal_moves_to_gh_and_stays_there(self):
        # 403 is the address's quota; 422 is a page past the tenth of a long list.
        for code in (403, 422):
            opened = []

            def refuse(request, timeout):
                opened.append(request)
                raise urllib.error.HTTPError(request.full_url, code, "refused", {}, None)

            with self.subTest(code), environment(), unittest.mock.patch.object(feeds, "ANONYMOUS_REFUSED", False), unittest.mock.patch.object(
                feeds.urllib.request, "urlopen", refuse
            ), unittest.mock.patch.object(feeds.shutil, "which", lambda tool: "gh"), unittest.mock.patch.object(
                feeds, "run", lambda cmd, **_: json.dumps([cmd[-1]])
            ):
                first, second = feeds.gh_page("pulls", {"page": 1}), feeds.gh_page("pulls", {"page": 2})
                self.assertEqual(len(opened), 1)
                self.assertEqual((first, second), (["repos/KBVE/kbve/pulls?page=1"], ["repos/KBVE/kbve/pulls?page=2"]))

    def test_anonymous_without_gh_is_an_error_that_says_what_to_set(self):
        refuse = unittest.mock.Mock(side_effect=urllib.error.HTTPError("u", 422, "x", {}, None))
        with environment(), unittest.mock.patch.object(feeds, "ANONYMOUS_REFUSED", False), unittest.mock.patch.object(
            feeds.urllib.request, "urlopen", refuse
        ), unittest.mock.patch.object(feeds.shutil, "which", lambda tool: None), self.assertRaisesRegex(
            feeds.FeedError, "422 for issues; set GH_TOKEN or sign in with gh"
        ):
            feeds.gh_page("issues", {})

    def test_a_wrapped_list_is_read_until_a_short_page(self):
        pages = {1: {"workflow_runs": [{}] * 100}, 2: {"workflow_runs": [{}] * 3}}
        with unittest.mock.patch.object(feeds, "gh_page", lambda path, params: pages[params["page"]]):
            self.assertEqual(len(feeds.gh_list("actions/runs", {}, lambda last: True, key="workflow_runs")), 103)


class Kanban(unittest.TestCase):
    NOW = feeds.parse_ts("2026-11-21T12:00:00Z")

    @staticmethod
    def item(number, state="open", labels=(), assignees=(), created="2026-11-01"):
        return {
            "number": number,
            "title": f"t{number}",
            "state": state,
            "html_url": f"u/{number}",
            "labels": [{"name": label, "color": "ededed"} for label in labels],
            "assignees": [{"login": a} for a in assignees],
            "created_at": f"{created}T00:00:00Z",
            "milestone": None,
        }

    def test_columns_follow_state_then_labels_then_assignment(self):
        i = self.item
        out = feeds.transform_kanban(
            [
                i(1, state="closed"),
                i(2, labels=["status::theory", "type::bug"]),
                i(3, labels=["status::needs-review"]),
                i(4, labels=["status::approved"]),
                i(5, labels=["status::blocked"]),
                i(6, labels=["type::bug"], assignees=["a"]),
                i(7, assignees=["a"]),
                i(8),
            ],
            [i(9), i(10, state="closed")],
            self.NOW,
        )
        where = {it["number"]: col for col, items in out["columns"].items() for it in items}
        self.assertEqual(
            where,
            {1: "Done", 2: "Error", 3: "Review", 4: "Staging", 5: "Error", 6: "Error", 7: "Todo", 8: "Backlog", 9: "Review"},
        )
        self.assertEqual(out["project"]["total_items"], 9)
        self.assertEqual(sum(out["summary"].values()), 9)
        self.assertEqual(list(out["columns"]), feeds.KANBAN_COLUMNS)

    def test_rows_carry_the_page_contract_newest_first(self):
        out = feeds.transform_kanban(
            [self.item(1, created="2026-10-01", assignees=["a"]), self.item(2, created="2026-11-01", assignees=["b"])],
            [],
            self.NOW,
        )
        todo = out["columns"]["Todo"]
        self.assertEqual([r["number"] for r in todo], [2, 1])
        self.assertEqual(
            todo[0],
            {
                "type": "ISSUE",
                "number": 2,
                "title": "t2",
                "state": "OPEN",
                "url": "u/2",
                "assignees": ["b"],
                "labels": [],
                "date": "2026-11-01",
                "closed": None,
                "milestone": None,
            },
        )
        self.assertEqual(out["generated_at"], "2026-11-21T12:00:00Z")
        self.assertEqual(out["milestones"], [])

    def test_the_project_links_to_this_repositorys_issues_and_labels_are_their_names(self):
        with environment(GITHUB_REPOSITORY="o/r"), unittest.mock.patch.object(feeds, "GITHUB_WEB", "https://github.example"):
            out = feeds.transform_kanban([self.item(1, labels=["area::ci", "type::chore"])], [], self.NOW)
        self.assertEqual(out["project"], {"title": "KBVE", "url": "https://github.example/o/r/issues", "total_items": 1})
        self.assertEqual(out["columns"]["Backlog"][0]["labels"], ["area::ci", "type::chore"])

    def test_milestones_count_their_issues_not_pull_requests_in_due_order(self):
        ms = {"title": "M", "description": "d", "state": "open", "due_on": "2026-12-31T08:00:00Z", "html_url": "m/1"}
        early = {**ms, "title": "E", "state": "closed", "due_on": "2026-03-31T07:00:00Z", "html_url": "m/2"}
        undated = {**ms, "title": "U", "due_on": None, "html_url": "m/3"}
        out = feeds.transform_kanban(
            [
                {**self.item(1, state="closed"), "milestone": {"title": "M"}, "closed_at": "2026-11-20T08:00:00Z"},
                {**self.item(2), "milestone": {"title": "M"}},
                self.item(3),
            ],
            [{**self.item(4), "milestone": {"title": "M"}}],
            self.NOW,
            [undated, ms, early],
        )
        self.assertEqual([m["title"] for m in out["milestones"]], ["E", "M", "U"])
        self.assertEqual(out["milestones"][0]["state"], "CLOSED")
        self.assertEqual(
            out["milestones"][1],
            {"title": "M", "description": "d", "state": "OPEN", "start": None, "due": "2026-12-31", "url": "m/1", "open": 1, "closed": 1},
        )
        self.assertIsNone(out["milestones"][2]["due"])
        done = out["columns"]["Done"][0]
        self.assertEqual((done["closed"], done["milestone"]), ("2026-11-20", "M"))


if __name__ == "__main__":
    unittest.main()
