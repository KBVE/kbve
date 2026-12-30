"""What test-changed.sh --list lets through: run with `python3 test_test_changed.py`."""

import pathlib
import shutil
import subprocess
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
GOOD = "-- SEED\n-- ASSERT_AFTER_UP\nDO $$ BEGIN PERFORM 1; END $$;\n-- ASSERT_AFTER_DOWN\n"
OLD = "20260101000000_old"
NEW = "20261225000000_new"


class ListTest(unittest.TestCase):
    def setUp(self):
        self.dir = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.dir)
        shutil.copy(HERE / "test-changed.sh", self.dir)
        self.write(OLD, GOOD)
        self.git("init", "-q")
        self.commit()
        self.base = self.git("rev-parse", "HEAD")

    def git(self, *args):
        who = ("-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false")
        return subprocess.run(["git", *who, *args], cwd=self.dir, check=True, capture_output=True, text=True).stdout.strip()

    def commit(self):
        self.git("add", "-A", "--", "migrations", "migration-tests")
        self.git("commit", "-q", "--no-verify", "-m", "x")

    def write(self, name, test=None):
        for folder, suffix, text in (("migrations", ".sql", "-- migrate:up\n"), ("migration-tests", ".test.sql", test)):
            (self.dir / folder).mkdir(exist_ok=True)
            if text is not None:
                (self.dir / folder / (name + suffix)).write_text(text)

    def list(self):
        return subprocess.run(
            ["bash", "test-changed.sh", "--list", "--since", self.base], cwd=self.dir, capture_output=True, text=True
        )

    def refused(self, why):
        for state in ("uncommitted", "committed"):
            with self.subTest(state):
                out = self.list()
                self.assertEqual(out.returncode, 1, out.stdout + out.stderr)
                self.assertIn(why, out.stderr)
            if state == "uncommitted":
                self.commit()

    def test_a_tested_migration_is_named(self):
        self.write(NEW, GOOD)
        self.commit()
        out = self.list()
        self.assertEqual((out.returncode, out.stdout.split()), (0, [NEW]), out.stderr)

    def test_nothing_changed(self):
        out = self.list()
        self.assertEqual(out.returncode, 0)
        self.assertIn("no migration changed", out.stdout)

    def test_no_test(self):
        self.write(NEW)
        self.refused("has no migration-tests/")

    def test_names_dbmate_would_apply(self):
        for name in ("20261225000000_rv-dash", "20261225000000_Capital", "20261225000000_a space", "20261225000000", "2026_short"):
            with self.subTest(name):
                self.setUp()
                self.write(name, GOOD)
                self.refused("not named")

    def test_a_rename_to_an_odd_name(self):
        self.git("mv", f"migrations/{OLD}.sql", "migrations/20260101000000_old-er.sql")
        self.refused("not named")

    def test_an_empty_test(self):
        for body in ("", "-- SELECT 1;\n", "/* SELECT 1; */\n", "/*\nSELECT 1;\n*/\n", "/* a; */ -- b; /*\n", "/* /* a */ b; */\n", "SELECT ';'\n"):
            with self.subTest(body):
                self.setUp()
                self.write(NEW, f"-- SEED\nSELECT 1;\n-- ASSERT_AFTER_UP\n{body}-- ASSERT_AFTER_DOWN\nSELECT 1;\n")
                self.refused("no statement under -- ASSERT_AFTER_UP")

    def test_a_statement_beside_a_comment_or_a_string(self):
        for body in ("/* a; */ SELECT 1;\n", "/*\na;\n*/ SELECT 1;\n", "-- /*\nSELECT 1;\n", "SELECT '--';\n", "SELECT '/*';\n", "/* it's */ SELECT 1; -- it's\n", 'SELECT 1 AS "/*";\n'):
            with self.subTest(body):
                self.setUp()
                self.write(NEW, f"-- ASSERT_AFTER_UP\n{body}-- ASSERT_AFTER_DOWN\n")
                self.assertEqual(self.list().returncode, 0)

    def test_an_empty_file(self):
        self.write(NEW, "")
        self.refused("no statement under -- ASSERT_AFTER_UP")

    def test_a_deleted_test(self):
        (self.dir / f"migration-tests/{OLD}.test.sql").unlink()
        self.refused(f"{OLD} has no migration-tests/")

    def allow(self, what, why="never applied"):
        (self.dir / "rewritten.txt").write_text(f"# why\n{OLD} {what} {why}\n")

    def drop(self):
        (self.dir / f"migrations/{OLD}.sql").unlink()
        (self.dir / f"migration-tests/{OLD}.test.sql").unlink()

    def test_a_deleted_migration(self):
        self.drop()
        self.refused(f"migrations/{OLD}.sql is on main and is gone")

    def test_a_renumbered_migration(self):
        self.git("mv", f"migrations/{OLD}.sql", f"migrations/{NEW}.sql")
        self.git("mv", f"migration-tests/{OLD}.test.sql", f"migration-tests/{NEW}.test.sql")
        self.refused(f"migrations/{OLD}.sql is on main and is gone or renamed")

    def test_an_edited_migration(self):
        (self.dir / f"migrations/{OLD}.sql").write_text("-- migrate:up\nSELECT 2;\n")
        self.refused(f"migrations/{OLD}.sql is on main and has another up part")

    def test_a_mended_down_part_or_test(self):
        (self.dir / f"migrations/{OLD}.sql").write_text("-- migrate:up\n-- migrate:down\nSELECT 2;\n")
        (self.dir / f"migration-tests/{OLD}.test.sql").write_text(GOOD + "SELECT 1;\n")
        out = self.list()
        self.assertEqual((out.returncode, out.stdout.split()), (0, [OLD]), out.stderr)

    def test_a_deletion_a_person_allowed(self):
        self.drop()
        self.allow("gone")
        self.assertEqual(self.list().returncode, 0)
        self.allow("gone", why="")
        self.refused("is gone")

    def test_an_edit_a_person_allowed_is_that_edit_alone(self):
        file = self.dir / f"migrations/{OLD}.sql"
        file.write_text("-- migrate:up\nSELECT 2;\n")
        self.allow(self.git("hash-object", str(file)))
        out = self.list()
        self.assertEqual((out.returncode, out.stdout.split()), (0, [OLD]), out.stderr)
        file.write_text("-- migrate:up\nSELECT 3;\n")
        self.refused("has another up part")


if __name__ == "__main__":
    unittest.main()
