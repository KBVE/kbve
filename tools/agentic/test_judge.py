import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import judge  # noqa: E402

RS = "app/src/lib.rs"
TS = "web/src/view.ts"
SPEC = "web/src/view.test.ts"

CODE = "fn value() -> u32 {{ {n} }}\n"
OLD_TEST = "    #[test]\n    fn old() { assert!(true); }\n"
NEW_TEST = "\n    #[test]\n    fn fresh() { assert_eq!(super::value(), 2); }\n"


def rust(n, *tests):
    return CODE.format(n=n) + "\n#[cfg(test)]\nmod tests {\n" + "".join(tests) + "}\n"


# Stands in for cargo: `fresh` passes where value() is 2.
CARGO = """
import pathlib, sys
names = sys.argv[sys.argv.index("--") + 1:]
text = pathlib.Path("app/src/lib.rs").read_text()
bad = False
for n in ["old", "fresh"]:
    if n in names and f"fn {n}(" in text:
        ok = n == "old" or "{ 2 }" in text
        bad |= not ok
        print(f"test tests::{n} ... {'ok' if ok else 'FAILED'}")
sys.exit(101 if bad else 0)
"""

VITEST = """
import json, pathlib, sys
out = next(a for a in sys.argv if a.startswith("--outputFile=")).split("=", 1)[1]
for a in sys.argv[1:]:
    assert a.startswith("--") or pathlib.Path(a).is_absolute(), a
ok = "2" in pathlib.Path("web/src/view.ts").read_text()
results = [{"fullName": "view it's two", "title": "it's two",
            "status": "passed" if ok else "failed"}]
pathlib.Path(out).write_text(json.dumps({"testResults": [{"assertionResults": results}]}))
sys.exit(0 if ok else 1)
"""


def suite(runner, path, script, **extra):
    return dict(
        runner=runner, paths=[path], command=[sys.executable, "-c", script], **extra
    )


def entry(**extra):
    return {
        "suites": [
            suite("cargo", "app/src/*", CARGO, **extra),
            suite("vitest", "web/src/*", VITEST, **extra),
        ]
    }


class Findings(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.top = Path(tmp.name).resolve()
        self.tree = self.top / "repo"
        self.tree.mkdir()
        self.trees = self.top / "trees"
        patch = mock.patch.object(judge.harness, "worktrees", return_value=self.trees)
        patch.start()
        self.addCleanup(patch.stop)
        self.git("init", "-q")
        self.base = self.commit(
            {
                RS: rust(1, OLD_TEST),
                TS: "export const n = 1;\n",
                "kube/x.yaml": "a: 1\n",
            }
        )

    def git(self, *a):
        return subprocess.run(
            ["git", "-c", "user.name=t", "-c", "user.email=t@t", *a],
            cwd=self.tree,
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()

    def commit(self, files):
        for path, text in files.items():
            p = self.tree / path
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_bytes(text.encode())
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "x")
        return self.git("rev-parse", "HEAD")

    def test_a_file_that_handles_sign_in_is_refused_under_any_name(self):
        body = {RS: rust(2, OLD_TEST, NEW_TEST)}
        for was, now in (("isStaff;\n", "1;\n"), ("1;\n", "isStaff;\n")):
            with self.subTest(now=now):
                self.base = self.commit({TS: was, RS: rust(1, OLD_TEST)})
                self.assertEqual(
                    self.judged({TS: now, **body}),
                    [f"{TS}: handles something sensitive (isStaff)"],
                )

    def judged(self, files, **extra):
        self.commit(files)
        return judge.findings(self.tree, self.base, entry(**extra), timeout=60)

    def cargo_gives(self, *results):
        runs = iter(results)
        return mock.patch.dict(judge.RUNNERS, cargo=lambda *a: next(runs))

    def test_a_fix_with_a_test_that_fails_on_base_passes(self):
        self.assertEqual(self.judged({RS: rust(2, OLD_TEST, NEW_TEST)}), [])

    def test_the_base_checkout_is_gone_and_the_task_untouched(self):
        self.judged({RS: rust(2, OLD_TEST, NEW_TEST)})
        self.assertEqual(list(self.trees.iterdir()), [])
        self.assertEqual(len(self.git("worktree", "list").splitlines()), 1)
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_a_test_that_passes_on_base_proves_nothing(self):
        good = (0, {"tests::fresh": ("fresh", True)})
        with self.cargo_gives(good, good):
            out = self.judged({RS: rust(2, OLD_TEST, NEW_TEST)})
        self.assertEqual(out, ["no added test runs and fails on base"])

    def test_a_base_that_does_not_compile_proves_nothing(self):
        with self.cargo_gives((0, {"t::fresh": ("fresh", True)}), (101, {})):
            out = self.judged({RS: rust(2, OLD_TEST, NEW_TEST)})
        self.assertEqual(out, ["no added test runs and fails on base"])

    def test_an_old_test_failing_on_base_proves_nothing(self):
        with self.cargo_gives(
            (0, {"t::fresh": ("fresh", True)}), (101, {"t::old": ("old", False)})
        ):
            out = self.judged({RS: rust(2, OLD_TEST, NEW_TEST)})
        self.assertEqual(out, ["no added test runs and fails on base"])

    def test_a_fix_with_no_test_fails(self):
        out = self.judged({RS: rust(2, OLD_TEST)})
        self.assertEqual(out, ["adds no test the guard can name"])

    def test_a_test_the_change_does_not_pass_fails(self):
        out = self.judged({RS: rust(3, OLD_TEST, NEW_TEST)})
        self.assertEqual(
            out,
            ["fresh: the added test does not pass", "cargo exits 101 with the change"],
        )

    def test_a_refused_diff_is_never_run(self):
        with mock.patch.object(judge, "run_suite", side_effect=AssertionError):
            out = self.judged({RS: rust(2, OLD_TEST, NEW_TEST), "kube/x.yaml": "a: 2\n"})
        self.assertEqual(out, ["kube/x.yaml: on the deny list"])

    def test_a_rename_out_of_a_denied_path_is_seen(self):
        self.git("mv", "kube/x.yaml", "app/src/x.yaml")
        self.assertIn("kube/x.yaml: on the deny list", self.judged({}))

    def test_git_config_does_not_hide_a_path(self):
        self.git("config", "diff.noprefix", "true")
        self.git("config", "color.diff", "always")
        out = self.judged({"kube/x.yaml": "a: 2\n"})
        self.assertEqual(out, ["kube/x.yaml: on the deny list"])

    def test_a_carriage_return_does_not_forge_a_header(self):
        self.commit({RS: rust(2, OLD_TEST, "    // x\rdiff --git a/y b/y\n")})
        files = judge.guard.files(judge.diff(self.tree, self.base))
        self.assertEqual([f.paths for f in files], [[RS]])

    def test_uncommitted_work_fails(self):
        self.commit({RS: rust(2, OLD_TEST, NEW_TEST)})
        (self.tree / "stray.txt").write_text("x")
        out = judge.findings(self.tree, self.base, entry())
        self.assertEqual(out, ["the worktree has uncommitted changes"])

    def test_a_project_outside_the_table_fails(self):
        out = judge.findings(self.tree, self.base, None)
        self.assertEqual(out, ["the project is not in triage.toml"])

    def test_a_new_vitest_file_is_laid_over_base(self):
        spec = "it('it\\'s two', () => { expect(n).toBe(2); });\n"
        out = self.judged({TS: "export const n = 2;\n", SPEC: spec})
        self.assertEqual(out, [])

    def test_setup_runs_in_both_checkouts_and_its_failure_fails(self):
        ran = self.top / "ran"
        mark = [sys.executable, "-c", f"open({str(ran)!r}, 'a').write('x')"]
        self.assertEqual(self.judged({RS: rust(2, OLD_TEST, NEW_TEST)}, setup=mark), [])
        self.assertEqual(ran.read_text(), "xx")
        bad = [sys.executable, "-c", "raise SystemExit(3)"]
        out = judge.findings(self.tree, self.base, entry(setup=bad))
        self.assertEqual(len(out), 1)
        self.assertIn("could not be run", out[0])

    def test_a_hang_fails(self):
        self.commit({RS: rust(2, OLD_TEST, NEW_TEST)})
        slow = {"suites": [suite("cargo", "app/src/*", "import time; time.sleep(30)")]}
        out = judge.findings(self.tree, self.base, slow, timeout=0.2)
        self.assertEqual(out, ["its tests ran past 0.2s"])


class Parts(unittest.TestCase):
    def test_tests_are_named(self):
        text = (
            "#[test]\n#[should_panic]\n// why\nfn a() {}\n"
            '#[tokio::test(flavor = "x")]\nasync fn b() {}\nfn c() {}\n'
        )
        self.assertEqual(judge.test_names("x.rs", text), {"a", "b"})
        text = "it('a', f);\ntest(\n\t\"b c\", f);\nit(`${d}`, f); submit('no');"
        self.assertEqual(judge.test_names("x.test.ts", text), {"a", "b c", "${d}"})

    def test_base_code_goes_under_head_tests(self):
        head = rust(2, OLD_TEST, NEW_TEST)
        want = rust(1, OLD_TEST, NEW_TEST)
        self.assertEqual(judge.with_tests(rust(1, OLD_TEST), head), want)
        self.assertEqual(judge.with_tests(CODE.format(n=1), head), want)

    def test_tests_that_do_not_part_from_the_code_are_refused(self):
        head = rust(2, NEW_TEST)
        for bad in (head + "\nfn after() {}\n", head + head, CODE):
            with self.subTest(bad=bad):
                self.assertIsNone(judge.with_tests(rust(1), bad))
        self.assertIsNone(judge.with_tests(rust(1) + "fn after() {}\n", head))

    def test_cargo_lines_are_read(self):
        out = "test a::b ... ok\ntest c - should panic ... FAILED\ntest d ... ignored\n"
        call = mock.Mock(return_value=mock.Mock(returncode=101, stdout=out))
        _, ran = judge.cargo({"command": ["cargo", "test"]}, None, {"b", "a"}, {}, call)
        self.assertEqual(ran, {"a::b": ("b", True), "c": ("c", False)})
        call.assert_called_once_with(["cargo", "test", "--", "a", "b"])


if __name__ == "__main__":
    unittest.main()
