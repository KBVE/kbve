import contextlib
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import claims  # noqa: E402

# Excerpts of pages as they were: kubectl at 4544f94a, jobboard at 9a286fe39, getting-started at fc53f2e86,
# with its clone URL pointed at the repo's former home.
FIXTURES = Path(__file__).resolve().parent / "fixtures"
LIVE = ("docs/project/graph.mdx", "docs/project/discordsh.mdx")
CLEAN = (
    *LIVE,
    "docs/application/argocd.mdx",
    "docs/application/blender.mdx",
    "docs/application/git.mdx",
    "docs/application/ios.mdx",
    "docs/application/kubernetes.mdx",
    "docs/application/rust.mdx",
    "docs/application/unreal.mdx",
    "docs/application/windmill.mdx",
    "docs/project/yuki.mdx",
)
# docs/ is an old copy here that other moves leave stale (kilobase:seal went with the image), so what it says is
# not checked until it moves.
DOCS_NOT_MOVED = "docs/ has not moved; restore this when it does"


class Parsing(unittest.TestCase):
    TREE = claims.Tree(["apps/a/x.rs", "tools/t/moon.yml"], {"a": {"build"}, "t": {"clean"}})
    PAGE = "\n".join(
        [
            "---",
            "href: https://github.com/KBVE/kbve/tree/main/apps/a",
            "---",
            "See `apps/a/` and `apps/a/x.rs:4-9`, not `apps/b`, `/bin/sh` or `dir/*.json`.",
            "```bash",
            "moon run a:build a:test -- --flag  # writes apps/a/out",
            "```",
            "Run `moon run :clean`, or read [the source](tools/t) and `.github/workflows/ci.yml`.",
        ]
    )

    def found(self):
        return [(n, kind, c, self.TREE.resolves(kind, c)) for n, kind, c in claims.find_claims(self.PAGE, self.TREE.roots)]

    def test_body_claims_resolve_against_the_tree(self):
        self.assertEqual(
            self.found(),
            [
                (4, "path", "apps/a", True),
                (4, "path", "apps/a/x.rs", True),
                (4, "path", "apps/b", False),
                (6, "task", "a:build", True),
                (6, "task", "a:test", False),
                (8, "task", ":clean", True),
                (8, "path", ".github/workflows/ci.yml", False),
                (8, "path", "tools/t", True),
            ],
        )

    def test_frontmatter_is_its_own_block(self):
        self.assertEqual(claims.frontmatter(self.PAGE).splitlines()[1], "href: https://github.com/KBVE/kbve/tree/main/apps/a")
        self.assertEqual(claims.frontmatter("no frontmatter"), "")

    def test_only_the_former_home_is_an_old_repo(self):
        text = "Not gitlab.com/kbve/workspace, nor gitlab.com/kbve/workspace-tools: github.com/KBVE/kbve."
        self.assertEqual(claims.find_claims(text, set()), [(1, "old-repo", "gitlab.com/kbve/workspace")])


class Inheritance(unittest.TestCase):
    FILES = {
        ".moon/workspace.yml": "projects:\n    sources:\n        named: 'apps/s'\n",
        ".moon/tasks/all.yml": "tasks:\n    fmt:\n        command: 'f'\n",
        ".moon/tasks/uv.yml": "inheritedBy:\n    tag: 'uv'\ntasks:\n    sync:\n        command: 'u'\n",
        ".moon/tasks/rust.yml": "inheritedBy:\n    toolchain: 'rust'\ntasks:\n    clippy:\n        command: 'c'\n",
        ".moon/tasks/old.yml": "inheritedBy:\n    file: 'old.txt'\ntasks:\n    legacy:\n        command: 'l'\n",
        "apps/a/moon.yml": "tags: ['uv', 'x']  # flow\ntasks:\n    own:\n        command: 'o'\n",
        "apps/b/moon.yml": "tags:\n    - uv\nworkspace:\n    inheritedTasks:\n        exclude: ['fmt']\n",
        "apps/b/Cargo.toml": "",
        "apps/c/moon.yml": "language: 'python'\n",
        "apps/c/old.txt": "",
        "apps/s/moon.yml": "tasks:\n    own_s:\n        command: 's'\n",
        "apps/e/moon.yml": "id: explicit\ntasks:\n    own_e:\n        command: 'e'\n",
    }

    def tasks(self, more=None):
        files = {**self.FILES, **(more or {})}
        return claims.project_tasks(files.__getitem__, set(files))

    def test_a_tasks_file_reaches_the_projects_its_conditions_name(self):
        tasks = self.tasks()
        self.assertEqual(tasks["a"], {"own", "fmt", "sync"})
        self.assertEqual(tasks["b"], {"sync", "clippy"})
        self.assertEqual(tasks["c"], {"fmt", "legacy"})

    def test_a_project_is_named_by_its_id_or_its_source(self):
        tasks = self.tasks()
        self.assertEqual(tasks["named"], {"own_s", "fmt"})
        self.assertEqual(tasks["explicit"], {"own_e", "fmt"})

    def test_a_condition_it_does_not_read_is_an_error(self):
        for name, text in (
            (".moon/tasks/lang.yml", "inheritedBy:\n    language: 'python'\ntasks:\n    x:\n        command: 'x'\n"),
            (".moon/tasks/ts.yml", "inheritedBy:\n    toolchain: 'deno'\ntasks:\n    x:\n        command: 'x'\n"),
            ("apps/d/moon.yml", "workspace:\n    inheritedTasks:\n        rename: {fmt: format}\n"),
        ):
            with self.subTest(name), self.assertRaises(ValueError):
                self.tasks({name: text})


class SourcePaths(unittest.TestCase):
    TREE = claims.Tree(["apps/a/x.rs", "apps/a/part/y.rs"], {})

    def found(self, *frontmatter, body="source_path: apps/body"):
        text = "\n".join(["---", *frontmatter, "---", body])
        return [(n, c, self.TREE.resolves(kind, c)) for n, kind, c in claims.find_claims(text, self.TREE.roots)]

    def test_top_level_and_part_paths_resolve_against_the_tree(self):
        self.assertEqual(
            self.found(
                "title: A",
                'source_path: "apps/a/"',
                "parts:",
                "    - source_path: apps/a/part  # nested",
                "      resource_path: apps/skipped",
                "    - name: gone",
                "      source_path: packages/gone",
                "status: active",
            ),
            [(3, "apps/a", True), (5, "apps/a/part", True), (8, "packages/gone", False)],
        )

    def test_a_prefix_of_a_directory_name_is_not_the_directory(self):
        self.assertEqual(self.found("source_path: apps/a/par"), [(2, "apps/a/par", False)])

    def test_only_an_archived_page_may_name_code_that_is_gone(self):
        self.assertEqual(self.found("source_path: apps/gone", "status: archived"), [])
        for status in ("deprecated", "active"):
            self.assertEqual(self.found("source_path: apps/gone", f"status: {status}"), [(2, "apps/gone", False)])
        self.assertEqual(
            self.found("source_path: apps/gone", "parts:", "    - status: archived"), [(2, "apps/gone", False)]
        )

    def test_an_archived_page_body_claims_nothing(self):
        body = "Run `moon run gone:build` from `apps/gone/src`."
        self.assertEqual(self.found("status: archived", body=body), [])
        self.assertEqual(
            self.found("status: active", body=body), [(4, "gone:build", False), (4, "apps/gone/src", False)]
        )


class AgainstTheTree(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tree = claims.load_tree()

    def unresolved(self, page):
        found = claims.find_claims(Path(page).read_text(), self.tree.roots)
        return {(kind, c) for _, kind, c in found if not self.tree.resolves(kind, c)}

    def test_tasks_are_own_inherited_and_by_id(self):
        tasks = self.tree.tasks
        self.assertLessEqual({"test", "page"}, tasks["docs-claims"])
        self.assertFalse({"build", "run", "container"} & tasks["docs-claims"])

    @unittest.skip(DOCS_NOT_MOVED)
    def test_live_pages_pass(self):
        for page in CLEAN:
            self.assertEqual(self.unresolved(claims.ROOT / page), set(), page)

    @unittest.skip(DOCS_NOT_MOVED)
    def test_every_source_path_exists(self):
        checked = 0
        for page in claims.hand_written(self.tree):
            for n, kind, c in claims.find_claims((claims.ROOT / page).read_text(), self.tree.roots):
                if kind == "source":
                    checked += 1
                    self.assertTrue(self.tree.resolves(kind, c), f"{page}:{n} {c}")
        self.assertGreater(checked, 50)

    @unittest.skip(DOCS_NOT_MOVED)
    def test_mobile_guides_name_only_paths_that_exist(self):
        for page in ("docs/application/ios.mdx", "docs/application/android.mdx"):
            text = (claims.ROOT / page).read_text()
            paths = {c for _, kind, c in claims.find_claims(text, self.tree.roots) if kind == "path"}
            self.assertLessEqual({"crates/kbve_wgpu", "packages/rn"}, paths, page)
            self.assertLessEqual({c for _, c in self.unresolved(claims.ROOT / page)}, {"gitlab.com/kbve/workspace"}, page)
            self.assertIn('id="mobile-direction"', text)


class StalePages(unittest.TestCase):
    TREE = claims.Tree(
        ["kube/README.md", "services/kubectl/src/main.rs", "apps/jobboard/src/main.rs"],
        {"kbve-web": {"dev"}, "jobboard": {"build"}},
    )

    def unresolved(self, page):
        found = claims.find_claims((FIXTURES / page).read_text(), self.TREE.roots)
        return {(kind, c) for _, kind, c in found if not self.TREE.resolves(kind, c)}

    def test_stale_pages_fail(self):
        self.assertEqual(
            self.unresolved("kubectl.mdx"),
            {
                ("path", "kube/kubevirt/autologon/job.yaml"),
                ("path", "kube/agones/factorio/manifests/rotation-cronjob.yaml"),
                ("old-repo", "gitlab.com/kbve/workspace"),
            },
        )
        self.assertEqual(
            self.unresolved("jobboard.mdx"),
            {("task", "jobboard:container"), ("path", "apps/jobboard/src/proto/jobboard.rs")},
        )
        self.assertEqual(self.unresolved("getting-started.mdx"), {("old-repo", "gitlab.com/kbve/workspace")})


def drop_git_variables(case):
    """A hook's GIT_DIR would point the fixture's git at the real repo."""
    patch = mock.patch.dict(os.environ)
    patch.start()
    case.addCleanup(patch.stop)
    for name in [n for n in os.environ if n.startswith("GIT_")]:
        del os.environ[name]


class Scratch(unittest.TestCase):
    PAGE = "docs/project/a.mdx"
    OLD = "---\nversion: 0.1.0\n---\nSee `apps/a/x.rs` and `apps/gone/x.rs`.\n"

    def setUp(self):
        drop_git_variables(self)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.git("init", "-q")
        self.write(".moon/workspace.yml", "projects:\n    sources:\n        a: 'apps/a'\n")
        self.write("apps/a/x.rs", "")
        self.write(self.PAGE, self.OLD)
        self.commit()

    def commit(self):
        self.git("add", ".")
        identity = ("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false")
        self.git(*identity, "-c", "core.hooksPath=/dev/null", "commit", "-qm", "base")

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True)

    def write(self, path, text):
        p = self.root / path
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)


class Check(Scratch):
    STALE = "path apps/gone/x.rs unresolved"

    def run_check(self, text):
        self.write(self.PAGE, text)
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = claims.check([self.root / self.PAGE], claims.load_tree(self.root), "HEAD", self.root)
        return code, out.getvalue().splitlines()

    def test_check_is_red_only_on_an_unresolved_claim(self):
        self.assertEqual(self.run_check(self.OLD), (1, [f"{self.PAGE}:4 {self.STALE}"]))
        self.assertEqual(self.run_check(self.OLD.replace("apps/gone/x.rs", "apps/a")), (0, []))

    def test_a_line_added_above_a_claim_moves_its_number(self):
        page = self.OLD.replace("See", "One more line.\nSee")
        self.assertEqual(self.run_check(page), (1, [f"{self.PAGE}:5 {self.STALE}"]))


class TaskCheck(unittest.TestCase):
    def test_explicit_pages_and_base_use_the_original_check_even_in_a_pr(self):
        with (
            mock.patch.dict(os.environ, {"GITHUB_BASE_REF": "dev"}),
            mock.patch.object(claims, "load_tree", return_value="tree"),
            mock.patch.object(claims, "check", return_value=1) as check,
            mock.patch.object(claims, "changed") as changed,
        ):
            result = claims.main(["task-check", "--page", "one.mdx", "--page", "two.mdx", "--base", "HEAD"])
        self.assertEqual(result, 1)
        check.assert_called_once_with(["one.mdx", "two.mdx"], "tree", "HEAD")
        changed.assert_not_called()

    def test_no_arguments_check_changed_pages_at_the_pr_merge_base(self):
        with (
            mock.patch.dict(os.environ, {"GITHUB_BASE_REF": "dev"}),
            mock.patch.object(claims, "git", return_value="merge-sha\n") as git,
            mock.patch.object(claims, "load_tree", return_value="tree"),
            mock.patch.object(claims, "changed", return_value=1) as changed,
        ):
            result = claims.main(["task-check"])
        self.assertEqual(result, 1)
        git.assert_called_once_with("merge-base", "origin/dev", "HEAD")
        changed.assert_called_once_with("merge-sha", "tree")

    def test_no_pr_skips_and_unavailable_pr_base_fails(self):
        with mock.patch.dict(os.environ, {"GITHUB_BASE_REF": ""}), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(claims.main(["task-check"]), 0)
        with (
            mock.patch.dict(os.environ, {"GITHUB_BASE_REF": "missing"}),
            mock.patch.object(claims, "git", side_effect=subprocess.CalledProcessError(1, "git")),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(claims.main(["task-check"]), 1)

    def test_base_without_page_is_rejected(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised:
            claims.main(["task-check", "--base", "HEAD"])
        self.assertEqual(raised.exception.code, 2)


class TaskCheckIntegration(Scratch):
    def run_task(self, *args):
        load_tree, check, changed, git = claims.load_tree, claims.check, claims.changed, claims.git
        with (
            mock.patch.dict(os.environ, {"GITHUB_BASE_REF": "dev"}),
            mock.patch.object(claims, "load_tree", side_effect=lambda: load_tree(self.root)),
            mock.patch.object(claims, "check", side_effect=lambda p, t, b: check(p, t, b, self.root)),
            mock.patch.object(claims, "changed", side_effect=lambda b, t: changed(b, t, self.root)),
            mock.patch.object(claims, "git", side_effect=lambda *a, **_: git(*a, root=self.root)),
            contextlib.redirect_stdout(io.StringIO()) as out,
        ):
            code = claims.main(["task-check", *args])
        return code, out.getvalue().splitlines()

    def test_explicit_page_checks_existing_stale_claim_and_frontmatter(self):
        self.write(self.PAGE, self.OLD.replace("0.1.0", "0.2.0"))
        self.assertEqual(
            self.run_task("--page", str(self.root / self.PAGE), "--base", "HEAD"),
            (1, [f"{self.PAGE}:4 path apps/gone/x.rs unresolved", f"{self.PAGE}: frontmatter differs from HEAD"]),
        )

    def test_pr_checks_only_new_stale_claims_against_merge_base(self):
        self.git("update-ref", "refs/remotes/origin/dev", "HEAD")
        self.write(self.PAGE, self.OLD + "Also `apps/nope`.\n")
        self.assertEqual(self.run_task(), (1, [f"{self.PAGE}:5 path apps/nope unresolved"]))


class Census(Scratch):
    def test_a_stale_page_names_its_last_body_commit_not_a_release_bump(self):
        first = subprocess.run(
            ["git", "log", "-1", "--format=%h %as"], cwd=self.root, check=True, capture_output=True, text=True
        ).stdout.strip()
        self.write(self.PAGE, self.OLD.replace("0.1.0", "0.1.1"))
        self.commit()
        with contextlib.redirect_stdout(io.StringIO()) as out:
            claims.census(claims.load_tree(self.root), self.root)
        text = out.getvalue()
        self.assertIn("| `project` | 1 | 1 | 2 | 1 |", text)
        self.assertIn(f"### `{self.PAGE}`\n\nLast body commit: {first}.\n\n- `:4` path `apps/gone/x.rs`", text)


class Changed(Scratch):
    def run_changed(self):
        self.git("add", "-N", ".")
        with contextlib.redirect_stdout(io.StringIO()) as out:
            code = claims.changed("HEAD", claims.load_tree(self.root), self.root)
        return code, out.getvalue().splitlines()

    def test_a_release_bump_is_not_charged_for_old_claims(self):
        self.write(self.PAGE, self.OLD.replace("0.1.0", "0.2.0"))
        self.assertEqual(self.run_changed(), (0, []))

    def test_a_new_stale_claim_fails_and_the_old_one_stays_quiet(self):
        self.write(self.PAGE, self.OLD + "Also `apps/nope`, and `apps/a`.\n")
        self.assertEqual(self.run_changed(), (1, [f"{self.PAGE}:5 path apps/nope unresolved"]))

    def test_a_source_path_the_change_breaks_fails_and_an_old_one_stays_quiet(self):
        old = self.OLD.replace("version", "source_path: apps/gone\nversion")
        self.write(self.PAGE, old)
        self.commit()
        self.write(self.PAGE, old + "One more line.\n")
        self.assertEqual(self.run_changed(), (0, []))
        self.write(self.PAGE, old.replace("apps/gone\n", "apps/nope\n"))
        self.assertEqual(self.run_changed(), (1, [f"{self.PAGE}:2 source apps/nope unresolved"]))

    def test_a_claim_the_change_breaks_fails_on_the_page_it_edits(self):
        page = self.OLD + "Run `moon run a:build`, and read `lone/y.rs`.\n"
        self.write(self.PAGE, page)
        self.write("apps/a/moon.yml", "tasks:\n    build:\n        command: 'true'\n")
        self.write("lone/y.rs", "")
        self.commit()
        self.git("rm", "-qr", "apps/a", "lone")
        self.write(self.PAGE, page + "One more line.\n")
        self.assertEqual(
            self.run_changed(),
            (
                1,
                [
                    f"{self.PAGE}:4 path apps/a/x.rs unresolved",
                    f"{self.PAGE}:5 task a:build unresolved",
                    f"{self.PAGE}:5 path lone/y.rs unresolved",
                ],
            ),
        )

    def test_a_new_page_answers_for_all_its_claims(self):
        self.write("docs/guides/b.mdx", "Read `apps/nope`.\n")
        self.assertEqual(self.run_changed(), (1, ["docs/guides/b.mdx:1 path apps/nope unresolved"]))

    def test_a_moved_page_keeps_its_old_claims(self):
        self.git("mv", self.PAGE, "docs/project/b.mdx")
        self.write("docs/project/b.mdx", self.OLD + "Also `apps/nope`.\n")
        self.assertEqual(self.run_changed(), (1, ["docs/project/b.mdx:5 path apps/nope unresolved"]))

    def test_deleted_pages_and_other_sections_are_left_alone(self):
        self.git("rm", "-q", self.PAGE)
        self.write("docs/journal/b.mdx", "Read `apps/nope`.\n")
        self.assertEqual(self.run_changed(), (0, []))

    def test_an_unknown_base_is_an_error(self):
        with self.assertRaises(subprocess.CalledProcessError):
            claims.changed("0" * 40, claims.load_tree(self.root), self.root)


class InheritedGitVariables(unittest.TestCase):
    def test_the_fixture_leaves_the_repo_they_name_alone(self):
        drop_git_variables(self)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        repo = Path(tmp.name)
        subprocess.run(["git", "init", "-q"], cwd=repo, check=True, capture_output=True)

        def files():
            return {p: p.read_bytes() for p in repo.rglob("*") if p.is_file()}

        before = files()
        with mock.patch.dict(os.environ, {"GIT_DIR": str(repo / ".git"), "GIT_WORK_TREE": str(repo)}):
            result = Changed("test_a_new_page_answers_for_all_its_claims").run()
        self.assertEqual(files(), before)
        self.assertTrue(result.wasSuccessful(), result.errors + result.failures)


if __name__ == "__main__":
    unittest.main()
