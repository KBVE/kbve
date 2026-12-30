import errno
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))

import needs
from test_package_inputs import tracked
from test_triage import agentic_test_inputs, moon_tasks, not_moved, project_dir

GAME = "chuckrpg-game:test"
ROOT = Path(__file__).resolve().parents[2]
GLB = b"glTF" * 100
OID = hashlib.sha256(GLB).hexdigest()
POINTER = f"version https://git-lfs.github.com/spec/v1\noid sha256:{OID}\nsize 400\n"


def pack(*sheets):
    """A container as crates/spritepack writes it."""

    def varint(n):
        out = bytearray()
        while n > 0x7F:
            out.append(n & 0x7F | 0x80)
            n >>= 7
        return bytes([*out, n])

    index, blobs = varint(len(sheets)), b""
    for name, data in sheets:
        index += varint(len(name)) + name.encode()
        index += b"".join(map(varint, (len(blobs), len(data), 384, 960)))
        blobs += data
    return b"SPAK" + (1).to_bytes(4, "little") + len(index).to_bytes(4, "little") + index + blobs


PACK = pack(("a/a.png", b"a" * 300), ("b/b.idx", b"b" * 70000))


class Whole(unittest.TestCase):
    def test_a_pack_cut_anywhere_or_grown_is_not_whole(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp) / "a.pak"
            for data, whole in (
                (PACK, True),
                (pack(), True),
                (PACK + b"x", False),
                (b"<html>not a pack</html>", False),
                *((PACK[:n], False) for n in (0, 4, 11, 12, 20, 40, 60, 5000, len(PACK) - 1)),
            ):
                with self.subTest(size=len(data)):
                    file.write_bytes(data)
                    self.assertEqual(needs.whole_pack(file), whole)


class Table(unittest.TestCase):
    """The table against the files that make a check need something. A check of
    a project that has not moved to this repository is skipped until it has."""

    def test_each_check_and_the_folder_of_each_file_exist(self):
        self.assertTrue(needs.NEEDS)
        for target, paths in needs.NEEDS.items():
            project, _, task = target.partition(":")
            where = not_moved(project)
            with self.subTest(target=target):
                if where:
                    self.skipTest(f"{where} is not in this tree")
                directory = project_dir(project)
                self.assertIsNotNone(directory, "no such moon project, was it renamed?")
                self.assertIn(task, moon_tasks(directory))
                self.assertTrue(paths)
            for path in paths:
                with self.subTest(path=path):
                    if where:
                        self.skipTest(f"{where} is not in this tree")
                    self.assertTrue(tracked(path if path != needs.PAK else f"{Path(path).parent}/*"))

    def test_every_lfs_file_a_suite_reads_is_listed(self):
        if where := not_moved(GAME.partition(":")[0]):
            self.skipTest(f"{where} is not in this tree")
        game = project_dir(GAME.partition(":")[0]).relative_to(ROOT).as_posix()
        self.assertEqual(game, needs.GAME)
        patterns = agentic_test_inputs()
        models = {Path(p).stem: p for p in tracked(f"{game}/public/*.glb")}
        texts = {p: (ROOT / p).read_text() for p in tracked(f"{game}/src/*.ts")}
        readers = [p for p, text in texts.items() if "../public/models/" in text]
        self.assertTrue(readers, f"no test under {game}/src reads a model")
        for reader in readers:
            with self.subTest(reader=reader):
                self.assertRegex(reader, r"\.(test|fixture)\.ts$", "needs.py reads no such file")
                self.assertTrue(
                    any(p.fullmatch(reader) for p in patterns),
                    "the inputs of the test task in tools/agentic/moon.yml miss it",
                )
                module = Path(reader).stem
                users = [t for p, t in texts.items() if p == reader or f"/{module}'" in t]
                words = set(re.findall(r"['/]([\w-]+)(?:\.glb)?'", "\n".join(users)))
                read = {models[w] for w in words & models.keys()}
                self.assertTrue(read)
                self.assertLessEqual(read, set(needs.NEEDS[GAME]))

    def test_every_check_that_packs_the_art_is_in_it(self):
        if where := not_moved("rareicon"):
            self.skipTest(f"{where} is not in this tree")
        config = (ROOT / "apps/rareicon/moon.yml").read_text()
        packed = re.findall(
            r"(?m)^    ([\w-]*check[\w-]*):\n        command: '.* -p rareicon .*--features (?:\S*,)?(?:web|pack)\b",
            config,
        )
        self.assertTrue(packed)
        listed = [t.partition(":")[2] for t, p in needs.NEEDS.items() if needs.PAK in p]
        self.assertEqual(sorted(packed), sorted(listed))


class Read(unittest.TestCase):
    """The files found in suites written here."""

    def found(self, suite, name="a.test.ts", **fixtures):
        with tempfile.TemporaryDirectory() as tmp:
            top = Path(tmp)
            for file in ("rolls.glb", "wolf.glb", "houses/inn.glb", "houses/inn_within.glb"):
                file = top / "game/public/models" / file
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text(POINTER)
            suite_file = top / "game/src/online" / name
            suite_file.parent.mkdir(parents=True)
            suite_file.write_text(suite)
            for fixture, text in fixtures.items():
                (top / f"game/src/{fixture}.fixture.ts").write_text(text)
            models = "game/public/models/"
            return [p.removeprefix(models) for p in needs.read_by_tests(top, "game")]

    def test_a_path_written_out_is_found_whether_or_not_it_is_there(self):
        self.assertEqual(self.found("read('../../public/models/new.glb')"), ["new.glb"])

    def test_a_name_put_in_at_run_time_is_one_the_suite_quotes(self):
        read = "const read = (n) => get(`../public/models/${n}.glb`);"
        self.assertEqual(self.found(f"{read} read('rolls'); read('gone')"), ["rolls.glb"])
        read = read.replace("models/", "models/houses/")
        self.assertEqual(self.found(f'{read} read("inn")'), ["houses/inn.glb"])

    def test_a_name_from_elsewhere_may_be_any_that_fits(self):
        self.assertEqual(
            self.found("HAMLET.map((h) => get(`../public/models/houses/${h.house}.glb`))"),
            ["houses/inn.glb", "houses/inn_within.glb"],
        )

    def test_a_fixture_is_read_with_the_suites_that_import_it(self):
        rig = "export const rig = (n) => get(`../public/models/${n}.glb`);"
        suite = "import { rig } from '../rig.fixture'; rig('wolf')"
        self.assertEqual(self.found(suite, rig=rig), ["wolf.glb"])
        self.assertEqual(self.found("rig('wolf')", rig=rig), [])
        pack = "import { rig } from './rig.fixture'; rig('rolls')"
        suite = "import { pack } from '../pack.fixture'"
        self.assertEqual(self.found(suite, rig=rig, pack=pack), ["rolls.glb"])

    def test_only_suites_are_read_and_a_tree_without_the_game_needs_nothing(self):
        self.assertEqual(self.found("'../public/models/wolf.glb'", "a.ts"), [])
        self.assertEqual(needs.read_by_tests(Path("/nowhere"), "game"), [])


@unittest.skipUnless(shutil.which("git"), "needs git")
class Fetch(unittest.TestCase):
    """A clone and a worktree of it, whose model is a pointer in both."""

    # A name of its own, so that these tests do not depend on which models the
    # game has: the table they read is set to it below.
    MODEL = f"{needs.GAME}/public/models/wolf.glb"

    def setUp(self):
        table = mock.patch.dict(needs.NEEDS, {GAME: [self.MODEL]})
        table.start()
        self.addCleanup(table.stop)
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.main = Path(tmp.name).resolve() / "main"
        self.wt = self.main.with_name("wt")
        (self.main / self.MODEL).parent.mkdir(parents=True)
        (self.main / self.MODEL).write_text(POINTER)
        (self.main / needs.PAK).parent.mkdir(parents=True)
        (self.main / ".gitignore").write_text("*.pak\n.moon/cache/\n")
        self.git("init", "-q")
        self.git("add", ".gitignore", "apps")
        self.git("commit", "-q", "-m", "a")
        self.git("worktree", "add", "-q", str(self.wt))
        self.store = self.main / ".git/lfs/objects" / OID[:2] / OID[2:4] / OID

    def git(self, *args):
        env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        who = ("-c", "user.name=t", "-c", "user.email=t@t")
        subprocess.run(["git", *who, *args], cwd=self.main, env=env, check=True)

    def stored(self, data):
        self.store.parent.mkdir(parents=True)
        self.store.write_bytes(data)
        self.store.chmod(0o444)

    def test_a_pointer_and_an_ignored_file_are_missing(self):
        targets = [GAME, "rareicon:game-check-wasm", "a:test"]
        self.assertEqual(
            needs.missing(self.wt, targets), {self.MODEL: OID, needs.PAK: ""}
        )
        self.assertEqual(needs.missing(self.wt, ["a:test"]), {})

    def test_a_pointer_becomes_a_copy_out_of_the_store(self):
        self.stored(GLB)
        self.assertEqual(needs.fetch(self.wt, self.MODEL, OID), self.store)
        file = self.wt / self.MODEL
        self.assertEqual(file.read_bytes(), GLB)
        self.assertFalse(file.is_symlink())
        self.assertNotEqual(file.stat().st_ino, self.store.stat().st_ino)
        self.assertTrue(os.access(file, os.W_OK))
        self.assertTrue(self.store.exists())
        self.assertNotIn(self.MODEL, needs.missing(self.wt, [GAME]))

    def test_git_calls_the_copy_unchanged_when_lfs_cleans_it_and_stages_nothing(self):
        self.stored(GLB)
        pointer = self.main.with_name("pointer")
        pointer.write_text(POINTER)
        attributes = self.main / ".git/info/attributes"
        attributes.parent.mkdir(exist_ok=True)
        attributes.write_text("*.glb filter=lfs\n")
        self.git("config", "filter.lfs.clean", f"cat >/dev/null; cat '{pointer}'")
        needs.fetch(self.wt, self.MODEL, OID)
        self.assertEqual(needs.git(self.wt, "status", "--porcelain").stdout, "")

    def test_without_the_lfs_filter_the_copy_is_never_staged(self):
        self.stored(GLB)
        self.git("config", "filter.lfs.clean", "cat")
        needs.fetch(self.wt, self.MODEL, OID)
        self.assertEqual(needs.git(self.wt, "diff", "--cached", "--name-only").stdout, "")

    def test_the_main_checkouts_file_stands_in_for_the_store(self):
        (self.main / self.MODEL).write_bytes(GLB)
        self.assertEqual(
            needs.fetch(self.wt, self.MODEL, OID), self.main / self.MODEL
        )

    def test_another_file_than_the_pointer_names_is_refused(self):
        self.stored(b"other")
        (self.main / self.MODEL).write_bytes(b"glTF of another commit")
        self.assertIsNone(needs.fetch(self.wt, self.MODEL, OID))
        self.assertEqual((self.wt / self.MODEL).read_text(), POINTER)
        self.assertEqual(self.parts(), [])
        self.assertIn(f"git lfs pull -I '{self.MODEL}'", needs.command(self.MODEL))

    def test_a_link_to_nowhere_is_replaced_by_a_file(self):
        (self.main / needs.PAK).write_bytes(PACK)
        (self.wt / needs.PAK).parent.mkdir(parents=True, exist_ok=True)
        (self.wt / needs.PAK).symlink_to("/nowhere/assets.pak")
        needs.fetch(self.wt, needs.PAK, "")
        self.assertFalse((self.wt / needs.PAK).is_symlink())
        self.assertEqual((self.wt / needs.PAK).read_bytes(), PACK)

    def parts(self):
        return list((self.wt / needs.PARTS).glob("*"))

    def test_a_pack_still_being_written_is_not_taken(self):
        (self.main / needs.PAK).write_bytes(PACK[: len(PACK) // 3])
        with self.assertRaisesRegex(needs.NotCopied, "not a whole pack.*game-assets"):
            needs.fetch(self.wt, needs.PAK, "")
        self.assertFalse((self.wt / needs.PAK).exists())
        self.assertEqual(self.parts(), [])

    def test_a_full_disk_is_named_and_leaves_nothing(self):
        self.stored(GLB)

        def full(source, part):
            Path(part).write_bytes(b"glTF")
            raise OSError(errno.ENOSPC, os.strerror(errno.ENOSPC), str(part))

        with mock.patch.object(needs.shutil, "copyfile", full):
            with self.assertRaisesRegex(needs.NotCopied, "No space left on device"):
                needs.fetch(self.wt, self.MODEL, OID)
        self.assertEqual((self.wt / self.MODEL).read_text(), POINTER)
        self.assertEqual(self.parts(), [])

    def test_a_killed_copys_part_is_ignored_by_git_and_later_removed(self):
        self.stored(GLB)
        old, live = needs.new_part(self.wt), needs.new_part(self.wt)
        os.utime(old, (0, time.time() - needs.STALE - 60))
        self.assertEqual(needs.git(self.wt, "status", "--porcelain").stdout, "")
        needs.fetch(self.wt, self.MODEL, OID)
        self.assertEqual(self.parts(), [live])

    def test_two_runs_at_once_both_get_the_file_whole(self):
        big = pack(("a.png", os.urandom(1 << 24)))
        (self.main / needs.PAK).write_bytes(big)
        file = self.wt / needs.PAK
        code = (
            "import sys, pathlib; sys.path.insert(0, sys.argv[1]); import needs\n"
            "top = pathlib.Path(sys.argv[2])\n"
            "assert needs.fetch(top, needs.PAK, '')\n"
            "assert needs.whole_pack(top / needs.PAK)\n"
        )
        here = str(Path(needs.__file__).parent)
        for delay in (0, 0.005, 0.02, 0.05):
            with self.subTest(delay=delay):
                file.unlink(missing_ok=True)
                runs = []
                for _ in range(2):
                    runs.append(
                        subprocess.Popen(
                            [sys.executable, "-B", "-c", code, here, str(self.wt)],
                            stderr=subprocess.PIPE, text=True,
                        )
                    )
                    time.sleep(delay)
                for run in runs:
                    self.assertEqual((run.communicate()[1], run.returncode), ("", 0))
                self.assertEqual(file.read_bytes(), big)
                self.assertEqual(self.parts(), [])

    def test_the_main_checkout_itself_has_no_other_to_copy_from(self):
        self.assertEqual(needs.missing(self.main, ["rareicon:game-check-wasm"]), {needs.PAK: ""})
        self.assertIsNone(needs.fetch(self.main, needs.PAK, ""))


if __name__ == "__main__":
    unittest.main()
