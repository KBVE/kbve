"""Optional, data-only supplementary checks; never part of test discovery."""

import contextlib
import fnmatch
import io
import os
import re
import shutil
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

PUBLIC = Path(__file__).resolve().parents[2]
CASES = (
    "test_needs.Table.test_each_check_and_the_folder_of_each_file_exist",
    "test_needs.Table.test_every_lfs_file_a_suite_reads_is_listed",
    "test_needs.Table.test_every_check_that_packs_the_art_is_in_it",
    "test_triage.Table.test_every_check_names_a_moon_task",
    "test_triage.Table.test_every_listed_path_is_in_the_tree",
    "test_triage.Table.test_the_task_runs_for_every_path_these_tests_read",
    "test_triage.Table.test_no_sensitive_name_sits_in_an_allowed_path",
    "test_triage.Table.test_a_sensitive_file_is_refused",
    "test_triage.Table.test_a_new_sensitive_file_in_an_allowed_directory_is_refused",
    "test_triage.Table.test_a_plain_fix_is_accepted",
    "test_package_inputs.PackageInputs.test_a_task_left_out_imports_no_package",
)


def local_files(root):
    """Only the host Git's index reader; no filters, hooks, or product commands."""
    git = shutil.which("git")
    if not git:
        raise ValueError("local Git is required")
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env["GIT_OPTIONAL_LOCKS"] = "0"
    out = subprocess.run(
        [git, "-c", "safe.directory=*", "-c", "core.fsmonitor=false",
         "ls-files", "-z"],
        cwd=root, env=env, capture_output=True, check=True,
    ).stdout
    return [p for p in out.decode("utf-8").split("\0") if p]


def contained(root, relative):
    candidate = root / relative
    if not candidate.resolve().is_relative_to(root):
        raise ValueError("reference input escapes its root")
    return candidate


def data_path(public, reference, files, prefixes):
    """Logical public paths, with missing product data read from the reference."""
    class DataPath(type(Path())):
        def relative(self):
            return Path(os.path.abspath(self)).relative_to(public).as_posix()

        def source(self):
            relative = self.relative()
            here = contained(public, relative)
            if here.exists():
                return here
            if any(relative == p or relative.startswith(p + "/") for p in prefixes):
                return contained(reference, relative)
            return here

        def read_text(self, *args, **kwargs):
            if not args and "encoding" not in kwargs:
                kwargs["encoding"] = "utf-8"
            return self.source().read_text(*args, **kwargs)

        def exists(self):
            return self.source().exists()

        def is_dir(self):
            return self.source().is_dir()

        def is_file(self):
            return self.source().is_file()

        def resolve(self, strict=False):
            # Fixture imports stay logical; source() bounds each eventual read.
            self.source()
            return type(self)(os.path.abspath(self))

        def rglob(self, pattern):
            base = self.relative().rstrip("/") + "/"
            paths = {
                p.relative_to(public).as_posix()
                for p in (public / self.relative()).rglob(pattern)
            }
            paths.update(
                p for p in files
                if p.startswith(base)
                and fnmatch.fnmatchcase(p.rsplit("/", 1)[-1], pattern)
                and any(p.startswith(prefix + "/") for prefix in prefixes)
            )
            return iter(type(self)(public / p) for p in sorted(paths))

    return DataPath


@contextlib.contextmanager
def reference_data(reference):
    import needs
    import test_needs as n
    import test_package_inputs as p
    import test_triage as t

    if (
        not reference.is_absolute()
        or str(reference).startswith(("\\\\", "//"))
        or not reference.is_dir()
    ):
        raise ValueError("an absolute local reference directory is required")
    reference = reference.resolve()
    if reference.is_relative_to(PUBLIC) or PUBLIC.is_relative_to(reference):
        raise ValueError("reference must be separate from the public checkout")
    public_files, external_files = local_files(PUBLIC), local_files(reference)
    # Only products missing from this checkout may borrow data. A partially
    # migrated product is still held to the public tree, not patched over.
    missing = {
        project: directory for project, directory in t.NOT_MOVED.items()
        if not any(p.startswith(directory + "/") for p in public_files)
    }
    prefixes = set(missing.values())
    if "rareicon" in missing:
        prefixes.add(missing["rareicon"].rsplit("/", 1)[0])
    # WITHOUT also contains the missing product's web tasks.
    files = sorted(set(public_files) | {
        p for p in external_files
        if any(p.startswith(prefix + "/") for prefix in prefixes)
    })
    path_type = data_path(PUBLIC, reference, files, prefixes)
    root = path_type(PUBLIC)
    original_project_dir = t.project_dir

    def project_dir(name):
        directory = original_project_dir(name)
        if directory is not None and directory.is_dir():
            return directory
        if name not in missing:
            return directory
        text = contained(reference, ".moon/workspace.yml").read_text()
        match = re.search(rf"^        {re.escape(name)}: '([^']+)'$", text, re.M)
        if match:
            candidate = root / match[1]
            return candidate if candidate.is_dir() else None
        tiers = re.findall(r"^        - '(\w+)/\*'$", text, re.M)
        return next(
            (directory for tier in tiers
             if (directory := root / tier / name).is_dir()),
            None,
        )

    def tracked(*patterns):
        # Git pathspec '*' spans directories; the existing callers use only it.
        return [f for f in files if not patterns or any(
            fnmatch.fnmatchcase(f, pattern.replace("\\", "/")) for pattern in patterns
        )]

    def setup_table(cls):
        cls.tree = files

    t.not_moved.cache_clear()
    try:
        with contextlib.ExitStack() as stack:
            for module in (n, p, t):
                stack.enter_context(mock.patch.object(module, "ROOT", root))
            for module, name, value in (
                (p, "tracked", tracked), (n, "tracked", tracked),
                (t, "project_dir", project_dir), (n, "project_dir", project_dir),
                (t.Table, "setUpClass", classmethod(setup_table)),
            ):
                stack.enter_context(mock.patch.object(module, name, value))
            # needs and triage.TABLE remain public code/config. Only the
            # discovered dependencies of a missing game use reference text.
            if "chuckrpg-game" in missing:
                stack.enter_context(mock.patch.dict(
                    needs.NEEDS,
                    {n.GAME: needs.read_by_tests(root, needs.GAME)},
                ))
            yield
    finally:
        t.not_moved.cache_clear()


def run_checks(label):
    # No traceback, subtest label, skip reason or assertion text is emitted.
    result = unittest.TestResult()
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        unittest.defaultTestLoader.loadTestsFromNames(CASES).run(result)
    print(
        f"{label}: tests={result.testsRun} failures={len(result.failures)} "
        f"errors={len(result.errors)} skips={len(result.skipped)}"
    )
    return result.wasSuccessful()


def main(args=None):
    args = sys.argv[1:] if args is None else args
    if len(args) not in (0, 2) or (args and args[0] != "--reference-root"):
        print("usage: reference_tests.py [--reference-root LOCAL_DIRECTORY]")
        return 2
    if sys.platform == "win32" and not sys.flags.utf8_mode:
        print("Windows requires Python UTF-8 mode; rerun with python -I -B -X utf8 "
              "tools\\agentic\\reference_tests.py and the same options.")
        return 2
    bytecode = sys.dont_write_bytecode
    sys.dont_write_bytecode = True
    # Suppress even incidental prints before generating the aggregate report.
    report = io.StringIO()
    try:
        with contextlib.redirect_stdout(report), contextlib.redirect_stderr(io.StringIO()):
            if not run_checks("public"):
                status = 1
            elif args:
                with reference_data(Path(args[1])):
                    status = 0 if run_checks("reference") else 1
            else:
                status = 0
    except Exception:
        print(report.getvalue(), end="")
        print("reference checks could not run; details suppressed")
        return 2
    finally:
        sys.dont_write_bytecode = bytecode
    print(report.getvalue(), end="")
    return status


if __name__ == "__main__":
    # -I removes script-directory imports; explicitly trust only this public
    # tool directory, never the reference root or ambient PYTHONPATH.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    raise SystemExit(main())
