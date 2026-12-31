import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import targets  # noqa: E402


def git(cwd, *args):
    subprocess.run(
        ["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *args],
        cwd=cwd, check=True, capture_output=True,
    )


def toolchain_missing(pin):
    """Why cargo in a folder holding this pin would not run it as installed, or None.

    rustup fetches a pinned toolchain it lacks, which a test must not need the network for.
    """
    if not pin.is_file():
        return f"{pin.name} is not in this tree"
    try:
        channel = tomllib.loads(pin.read_text(encoding="utf-8"))["toolchain"]["channel"]
        listed = subprocess.run(["rustup", "toolchain", "list"], capture_output=True, text=True, check=True).stdout
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError):
        return "rustup cannot say which toolchains are installed"
    if any(line.startswith(channel + "-") for line in listed.splitlines()):
        return None
    return f"the pinned toolchain {channel} is not installed"


class Sweep(unittest.TestCase):
    """A main checkout with one linked worktree holding an old build."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        top = Path(tmp.name).resolve()
        self.main, self.tree = top / "main", top / "side"
        self.main.mkdir()
        git(self.main, "init", "-q", "-b", "dev")
        (self.main / ".gitignore").write_text("target/\n/target-*/\n")
        git(self.main, "add", ".gitignore")
        git(self.main, "commit", "-qm", "first")
        git(self.main, "remote", "add", "origin", str(self.main))
        git(self.main, "fetch", "-q", "origin")
        git(self.main, "worktree", "add", "-q", "-b", "wt/side", str(self.tree))
        self.build(self.main)
        self.build(self.tree)
        self.paths = {"/somewhere/else"}
        self.common = self.main / ".git"
        self.enterContext(mock.patch.object(targets.claims, "started", return_value=12345))
        self.enterContext(mock.patch.dict(os.environ, {"AGENTIC_STATE_DIR": ""}))
        self.real_open_paths = targets.open_paths
        self.enterContext(mock.patch.object(targets, "open_paths", lambda: self.paths))

    def build(self, tree, name="debug"):
        d = tree / "target" / name / "build"
        d.mkdir(parents=True)
        (d.parent / ".cargo-lock").touch()
        self.age(tree)

    def age(self, tree, days=5):
        then = time.time() - days * 86400
        for base, dirs, files in os.walk(tree / "target"):
            for p in [base, *(os.path.join(base, n) for n in dirs + files)]:
                os.utime(p, (then, then))

    def sweep(self, apply=True):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            targets.sweep(self.main, apply)
        return out.getvalue()

    def kept(self, why):
        self.assertIn(why, self.sweep())
        self.assertTrue((self.tree / "target/debug").exists())

    def test_a_merged_idle_build_goes_and_its_worktree_stays(self):
        self.assertIn("would delete", self.sweep(apply=False))
        self.assertTrue((self.tree / "target").exists())
        self.sweep()
        self.assertFalse((self.tree / "target").exists())
        self.assertEqual(list(self.tree.glob("target-*")), [])
        self.assertTrue((self.tree / ".gitignore").exists())
        self.assertTrue((self.main / "target/debug").exists())

    def test_in_use(self):
        self.paths = {f"{self.tree}/src"}
        self.kept("in use")

    def test_a_neighbour_with_a_longer_name_is_not_use(self):
        self.paths = {f"{self.tree}-two/src"}
        self.assertIn("deleting", self.sweep())

    def test_built_lately(self):
        (self.tree / "target/debug/build/new").mkdir()
        self.kept("built lately")

    def test_uncommitted_edits(self):
        (self.tree / "new.rs").touch()
        self.kept("uncommitted edits")

    def test_unmerged_work(self):
        git(self.tree, "commit", "-q", "--allow-empty", "-m", "second")
        self.kept("not on origin/dev")

    def commit(self, tree, name, subject):
        (tree / name).write_text(name)
        git(tree, "add", name)
        git(tree, "commit", "-qm", subject)

    def test_the_same_subject_on_other_work_is_not_merged(self):
        self.commit(self.tree, "a", "second")
        self.commit(self.main, "b", "second")
        self.kept("not on origin/dev")

    def test_a_cherry_picked_commit_counts_as_merged(self):
        self.commit(self.tree, "a", "second")
        self.commit(self.main, "b", "third")
        self.commit(self.main, "a", "second")
        self.sweep()
        self.assertFalse((self.tree / "target").exists())

    def test_a_pull_request_of_several_commits_squashed_into_one_is_kept(self):
        # The squash is one patch, the sum of theirs, which git cherry matches to none of them.
        self.commit(self.tree, "a", "second")
        self.commit(self.tree, "b", "third")
        for name in ("a", "b"):
            (self.main / name).write_text(name)
        git(self.main, "add", "a", "b")
        git(self.main, "commit", "-qm", "second (#12)")
        self.kept("not on origin/dev")

    def test_anything_cargo_did_not_make(self):
        (self.tree / "target/rentearth-fbx/hero").mkdir(parents=True)
        self.age(self.tree)
        self.kept("holds more than builds: rentearth-fbx")

    def test_a_cross_build_is_cargos(self):
        self.build(self.tree, "wasm32-unknown-unknown/release")
        self.sweep()
        self.assertFalse((self.tree / "target").exists())

    def test_a_linked_target(self):
        (self.tree / "target").rename(self.main / "elsewhere")
        (self.tree / "target").symlink_to(self.main / "elsewhere")
        self.assertIn("is a link", self.sweep())
        self.assertTrue((self.main / "elsewhere/debug").exists())

    def test_a_worktree_another_session_holds(self):
        targets.claims.claim(self.common / "agentic/claims", str(self.tree), os.getpid() + 1)
        self.kept("held")

    def test_a_worktree_locked_by_hand(self):
        git(self.main, "worktree", "lock", "--reason", "mine", str(self.tree))
        other = self.main.parent / "other"
        git(self.main, "init", "-q", str(other))
        with mock.patch.dict(os.environ, {"GIT_DIR": str(other / ".git")}):
            self.assertIn("(held", self.sweep(apply=False))
            self.kept("(held")
            self.assertIn("held", targets.delete(self.tree, self.common))
            self.assertTrue((self.tree / "target").exists())

    def test_foreign_linked_worktree_at_registered_path(self):
        self.tree.rename(self.tree.with_name("moved"))
        other = self.main.parent / "other"
        git(self.main, "clone", "-q", str(self.main), str(other))
        git(other, "worktree", "add", "-q", "--detach", str(self.tree))
        self.build(self.tree)
        self.kept("not a linked worktree")

    def test_stamp_and_scratch_directories_with_exports(self):
        self.build(self.tree, "wasm32-unknown-unknown/debug")
        for name in ("wasm32-unknown-unknown/CACHEDIR.TAG", "tmp", "tests/trybuild",
                     "debug/deps", "debug/build/exports", "debug/x.dSYM"):
            path = self.tree / "target" / name
            path.mkdir(parents=True)
            (path / "export.fbx").touch()
            self.age(self.tree)
            self.kept("holds more than builds")
            shutil.rmtree(path)

    def test_the_dry_run_names_a_claim(self):
        targets.claims.claim(self.common / "agentic/claims", str(self.tree), os.getpid() + 1)
        self.assertIn("(held", self.sweep(apply=False))

    def test_unreadable_processes_touch_nothing(self):
        self.paths = None
        self.kept("nothing touched")

    def test_no_fetch_touches_nothing(self):
        git(self.main, "remote", "set-url", "origin", "/nowhere")
        self.kept("cannot fetch")

    def test_a_folder_that_only_has_the_name_stays(self):
        for name in ("target-reclaimed", targets.DOOMED + "old"):
            (self.tree / name / "exports").mkdir(parents=True)
        self.sweep()
        self.assertFalse((self.tree / "target").exists())
        for name in ("target-reclaimed", targets.DOOMED + "old"):
            self.assertTrue((self.tree / name / "exports").exists(), name)

    def test_a_stranger_inside_a_profile(self):
        for at in ("debug/exports/hero.fbx", "debug/notes.txt", "wasm32-unknown-unknown/release/art/x", "wasm32-unknown-unknown/notes"):
            with self.subTest(at):
                self.build(self.tree, "wasm32-unknown-unknown/release")
                odd = self.tree / "target" / at
                odd.parent.mkdir(parents=True, exist_ok=True)
                odd.touch()
                self.age(self.tree)
                self.kept("holds more than builds: " + "/".join(at.split("/")[:3 if "release" in at else 2]))
                shutil.rmtree(self.tree / "target")
                self.build(self.tree)

    def test_what_cargo_puts_in_a_profile_is_not_strange(self):
        debug = self.tree / "target/debug"
        for name in ("libx.rlib", "x.d", "libx.dylib"):
            (debug / name).touch()
        (debug / "x").touch(mode=0o755)
        (debug / "deps").mkdir()
        self.assertEqual(targets.strangers(self.tree / "target"), [])

    def test_the_processes_are_read_again_before_each_deletion(self):
        seen = [{"/else"}, {f"{self.tree}/src"}]
        with mock.patch.object(targets, "open_paths", lambda: seen.pop(0) if len(seen) > 1 else seen[0]):
            self.kept("in use")

    def test_the_build_is_looked_at_again_after_the_claim(self):
        claim = targets.claims.claim

        def and_build(*args, **kw):
            claim(*args, **kw)
            (self.tree / "target/debug/build/new").mkdir()

        with mock.patch.object(targets.claims, "claim", and_build):
            self.kept("built lately")

    def units(self):
        """Files as deep as cargo puts them, some linked as cargo links them."""
        debug = self.tree / "target/debug"
        for at in ("build/serde/0123456789abcdef/out", "build/serde/0123456789abcdef/fingerprint", "incremental/x-0123456789abc/s"):
            (debug / at).mkdir(parents=True)
            for name in ("a", "b"):
                (debug / at / name).write_text(at)
        os.link(debug / "build/serde/0123456789abcdef/out/a", debug / "x.d")
        self.age(self.tree)

    def stopped(self, after):
        """A sweep that is stopped once it has deleted so many files; returns what it left."""
        self.units()
        unlink, done = os.unlink, []

        def stop(path, *args, **kw):
            if "/target/" in str(path) and targets.DOOMED in str(path):
                if len(done) == after:
                    raise KeyboardInterrupt
                done.append(path)
            unlink(path, *args, **kw)

        with mock.patch.object(targets.os, "unlink", stop), self.assertRaises(KeyboardInterrupt):
            self.sweep()
        self.assertFalse((self.tree / "target").exists())
        (old,) = self.tree.glob(targets.DOOMED + "*")
        return old

    def test_a_stopped_run_is_finished_by_the_next(self):
        for after in (0, 1, 4, 7):
            with self.subTest(after):
                old = self.stopped(after)
                self.assertIn(f"would delete {old}", self.sweep(apply=False))
                self.assertIn("left by a run", self.sweep())
                self.assertEqual(list(self.tree.glob("target-*")), [])
                self.build(self.tree)

    def test_a_run_stopped_after_the_files_is_finished_by_the_next(self):
        with mock.patch.object(targets.os, "rmdir", side_effect=KeyboardInterrupt), self.assertRaises(KeyboardInterrupt):
            self.sweep()
        self.assertIn("left by a run", self.sweep())
        self.assertEqual(list(self.tree.glob("target-*")), [])

    def test_a_file_added_to_a_leftover_keeps_all_of_it(self):
        old = self.stopped(2)
        rest = targets.files(old / "target")
        deep = old / "target/debug/build/serde/0123456789abcdef/out/hero.fbx"
        for new in (old / "target/hero.fbx", deep):
            new.write_text("mine")
            self.assertIn("files added to a leftover", self.sweep(apply=False))
            self.assertIn("files added to a leftover", self.sweep())
            self.assertTrue(new.exists())
            new.unlink()
            self.assertEqual(targets.files(old / "target"), rest)

    def test_a_file_written_to_in_a_leftover_keeps_it(self):
        old = self.stopped(0)
        (old / "target/debug/x.d").write_text("mine now")
        self.assertIn("files added to a leftover", self.sweep())
        self.assertTrue((old / "target/debug/x.d").exists())

    def test_a_file_added_between_the_list_and_the_deletion_stays(self):
        self.units()
        rename = targets.Path.rename

        def and_add(path, to):
            (path / "debug/build/serde/0123456789abcdef/out/hero.fbx").write_text("mine")
            return rename(path, to)

        with mock.patch.object(targets.Path, "rename", and_add):
            self.assertIn("files added meanwhile", self.sweep())
        (new,) = self.tree.glob("target-*/target/debug/build/serde/*/out/hero.fbx")
        self.assertEqual(new.read_text(), "mine")

    def test_a_list_that_cannot_be_read_keeps_the_folder(self):
        old = self.stopped(1)
        for text in ("{", "[]"):
            (old / targets.LIST).write_text(text)
            self.sweep()
            self.assertTrue((old / "target/debug").exists(), text)

    def test_a_link_in_target_is_deleted_and_not_followed(self):
        self.units()
        out = self.tree / "target/debug/build/serde/0123456789abcdef/out"
        (out / "link").symlink_to(self.main / "target")
        self.age(self.tree)
        self.sweep()
        self.assertEqual(list(self.tree.glob("target*")), [])
        self.assertTrue((self.main / "target/debug/.cargo-lock").exists())

    def leave(self):
        old = self.tree / (targets.DOOMED + "old")
        old.mkdir()
        (old / targets.LIST).write_text(json.dumps(targets.files(self.tree / "target")))
        (self.tree / "target").rename(old / "target")
        return old

    def test_a_leftover_in_use_stays(self):
        old = self.leave()
        self.paths = {f"{old}/target/debug/x"}
        self.assertIn("in use", self.sweep())
        self.assertTrue((old / "target/debug").exists())

    def test_a_tracked_leftover_stays(self):
        old = self.leave()
        git(self.tree, "add", "-f", str(old / "target/debug/.cargo-lock"))
        self.assertIn("tracked leftover", self.sweep())
        self.assertTrue((old / "target/debug/.cargo-lock").exists())

    def test_strangers_in_cargos_present_layout(self):
        self.units()
        unit = "debug/build/serde/0123456789abcdef"
        self.assertEqual(targets.strangers(self.tree / "target"), [])
        for at in ("debug/build/serde/notes", f"{unit}/notes", f"{unit}/art/hero.fbx", "debug/build/art/exports/hero.fbx", "debug/build/art/exports/out/hero.fbx"):
            odd = self.tree / "target" / at
            odd.parent.mkdir(parents=True, exist_ok=True)
            odd.touch()
            self.age(self.tree)
            self.kept("holds more than builds: debug/build")
            odd.unlink()
            for d in odd.parents:
                if any(d.iterdir()):
                    break
                d.rmdir()

    @unittest.skipUnless(shutil.which("cargo"), "needs cargo")
    def test_a_folder_cargo_made(self):
        crate = self.main.parent / "crate"
        (crate / "src").mkdir(parents=True)
        (crate / "examples").mkdir()
        (crate / "Cargo.toml").write_text('[package]\nname = "probe"\nversion = "0.1.0"\nedition = "2021"\n')
        (crate / "build.rs").write_text("fn main() {}")
        (crate / "src/lib.rs").write_text("")
        for name in ("src/main.rs", "examples/show.rs"):
            (crate / name).write_text("fn main() {}")
        env = {k: v for k, v in os.environ.items() if not k.startswith(("CARGO_", "RUSTC_", "RUSTUP_TOOLCHAIN"))}
        pin = targets.ROOT / "rust-toolchain.toml"
        # The machine's own cargo, then the pinned one: their layouts differ.
        for pinned in (False, True):
            if pinned:
                if why := toolchain_missing(pin):
                    with self.subTest(pinned=pinned):
                        self.skipTest(why)
                    continue
                shutil.copy(pin, crate)
            shutil.rmtree(self.tree / "target", ignore_errors=True)
            for more in ([], ["--release"]):
                cmd = ["cargo", "build", "-q", "--all-targets", "--offline", "--target-dir", str(self.tree / "target"), *more]
                subprocess.run(cmd, cwd=crate, env=env, check=True, capture_output=True)
            with self.subTest(pinned=pinned):
                self.assertEqual(targets.strangers(self.tree / "target"), [])
                self.age(self.tree)
                self.sweep()
                self.assertEqual(list(self.tree.glob("target*")), [])

    def swap(self):
        """Another checkout in the worktree's place, by a link."""
        self.tree.rename(self.tree.with_name("moved"))
        self.tree.symlink_to(self.main)

    def test_a_link_to_the_main_checkout(self):
        self.swap()
        self.assertIn("(a link)", self.sweep())
        self.assertTrue((self.main / "target/debug").exists())

    def test_a_worktree_swapped_for_a_link_after_the_claim(self):
        old = self.main / (targets.DOOMED + "old")
        old.mkdir()
        (old / targets.LIST).write_text("{}")
        claim = targets.claims.claim

        def and_swap(*args, **kw):
            claim(*args, **kw)
            self.swap()

        with mock.patch.object(targets.claims, "claim", and_swap):
            self.assertIn("not a linked worktree", self.sweep())
        self.assertTrue((self.main / "target/debug").exists())
        self.assertTrue(old.exists())

    def test_only_a_linked_worktree_is_its_own(self):
        (self.tree / "sub").mkdir()
        self.assertTrue(targets.own_tree(self.tree, self.common))
        for other in (self.main, self.tree / "sub", self.tree / "none"):
            self.assertFalse(targets.own_tree(other, self.common), other)
        self.assertIn("not a linked", targets.keep(self.main, set(), self.common))

    def test_a_build_that_starts_while_the_size_is_measured(self):
        def and_build(path):
            (self.tree / "target/debug/build/new").mkdir()
            return "1 GB"

        with mock.patch.object(targets, "size", and_build):
            self.kept("built lately")

    def test_new_files_count_when_git_is_told_to_hide_them(self):
        git(self.main, "config", "status.showUntrackedFiles", "no")
        (self.tree / "new.rs").touch()
        self.kept("uncommitted edits")

    def test_a_merge_with_work_of_its_own(self):
        self.commit(self.main, "a", "second")
        git(self.tree, "checkout", "-q", "--detach")
        git(self.tree, "merge", "-q", "--no-ff", "--no-commit", "dev")
        (self.tree / "own").write_text("own")
        git(self.tree, "add", "own")
        git(self.tree, "commit", "-qm", "merge")
        self.kept("not on origin/dev")

    def test_a_branch_called_origin_dev_is_not_asked(self):
        self.commit(self.tree, "a", "second")
        git(self.tree, "branch", "origin/dev")
        self.kept("not on origin/dev")

    def test_the_callers_git_dir_does_not_answer(self):
        (self.tree / "new.rs").touch()
        with mock.patch.dict(os.environ, {"GIT_DIR": str(self.main / ".git"), "GIT_WORK_TREE": str(self.main)}):
            self.kept("uncommitted edits")

    def test_a_path_lsof_spells_otherwise(self):
        self.assertIn("lsof", self.renamed("s\u00efde"))

    def renamed(self, name):
        new = self.tree.with_name(name)
        git(self.main, "worktree", "move", str(self.tree), str(new))
        self.age(new)
        with mock.patch.object(targets, "linked", lambda root: [new]):
            return self.sweep()

    def test_a_process_list_cut_short_is_none(self):
        me = os.getpid()
        whole = {"lsof": (0, f"p{me}\nn/a\n"), "ps": (0, f" {me} python /b\n")}

        def answers(**change):
            said = whole | change
            run = lambda cmd, **_: subprocess.CompletedProcess(cmd, *said[cmd[0]])
            with mock.patch.object(targets.subprocess, "run", run):
                return self.real_open_paths()

        self.assertEqual(answers(), {"/a", "/b"})
        self.assertIsNone(answers(lsof=(1, whole["lsof"][1])))
        self.assertIsNone(answers(ps=(1, whole["ps"][1])))
        self.assertIsNone(answers(lsof=(0, "p1\nn/a\n")))
        self.assertIsNone(answers(ps=(0, " 1 init /b\n")))

    def test_install_from_a_linked_worktree_leaves_the_job_alone(self):
        run, called = subprocess.run, []

        def spy(cmd, **kw):
            if cmd[0] == "launchctl":
                called.append(cmd)
                return subprocess.CompletedProcess(cmd, 0)
            return run(cmd, **kw)

        with (
            mock.patch.object(targets, "ROOT", self.tree),
            mock.patch.object(targets.Path, "home", return_value=self.main),
            mock.patch.object(targets.subprocess, "run", spy),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            self.assertEqual(targets.launchd("install"), 1)
        self.assertEqual(called, [])


if __name__ == "__main__":
    unittest.main()
