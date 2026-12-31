"""A node task takes the workspace packages it builds from as inputs, theirs
included, and each vitest suite keeps its own cache folder.

Read as text: the CI image has neither moon nor a YAML parser.

The rules hold the members pnpm-workspace.yaml lists. A package it does not
list is an old copy that installs from the root package.json, and neither
names its workspace inputs nor keeps a cache folder of its own yet.
"""

import fnmatch
import json
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
READERS = re.compile(r"\b(vitest|vite|astro|tsc)\b")
CACHE = "node_modules/.vitest-cache"
# Suites that import no workspace package, and where their files are.
WITHOUT = {
    "apps/kbve/web:check-e2e": "e2e",
    "apps/memesh:check-e2e": "e2e",
    "apps/rareicon/web:typecheck": "e2e",
    # The tree that has not moved yet: its web-check-e2e is the typecheck above.
    "apps/rareicon:web-check-e2e": "web/e2e",
    "apps/rareicon:web-unit-e2e": "web/e2e",
}
# Protos reach every other package through the code generated from them.
GENERATED_FROM = {"schemas/proto": "packages/proto-zod"}


def tracked(*patterns):
    return subprocess.run(
        ["git", "-c", "safe.directory=*", "ls-files", *patterns],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout.splitlines()


def workspace(text):
    """The entries of a pnpm-workspace.yaml `packages:` list."""
    body = re.search(r"(?m)^packages:\n((?:[ ].*\n|\n)+)", text + "\n")
    lines = body[1].splitlines() if body else []
    return [m[1] for m in map(re.compile(r"\s+- ['\"]?([^'\"#\s]+)").match, lines) if m]


def listed(directory, entries):
    """Whether the entries name this directory: `*` is one folder, `**` any
    number of them, and a later `!` entry takes a directory out again."""
    found = False
    for entry in entries:
        pattern = re.escape(entry.lstrip("!").rstrip("/"))
        pattern = pattern.replace(r"\*\*", ".*").replace(r"\*", "[^/]*")
        if re.fullmatch(pattern, directory):
            found = not entry.startswith("!")
    return found


def packages():
    """package.json of every workspace member, by directory."""
    entries = workspace((ROOT / "pnpm-workspace.yaml").read_text())
    return {
        directory: json.loads((ROOT / path).read_text())
        for path in tracked("*/package.json")
        for directory in [path.rpartition("/")[0]]
        if listed(directory, entries)
    }


def closure(directory, manifests):
    """Directories of the packages it builds from. Of a dependency only the
    runtime ones count, since nothing else of it reaches the dependent."""
    where = {m.get("name"): d for d, m in manifests.items()}
    found = set()
    queue = [(directory, ("dependencies", "devDependencies", "peerDependencies"))]
    while queue:
        at, sections = queue.pop()
        for section in sections:
            for name, version in manifests[at].get(section, {}).items():
                target = where.get(name)
                if not version.startswith("workspace:") or target in found:
                    continue
                if GENERATED_FROM.get(target, directory) != directory:
                    continue
                found.add(target)
                queue.append((target, ("dependencies", "peerDependencies")))
    return found


def read_files(directory, manifest):
    """One file a dependent can read per top-level folder of its exports."""
    out = {f"{directory}/package.json"}
    if directory in GENERATED_FROM:
        return out | {f"{directory}/kbve/x/v1/x.proto"}
    exported = json.dumps(manifest.get("exports"))
    folders = set(re.findall(r': "\./([\w-]+)/', exported))
    return out | {f"{directory}/{folder}/x/x.ts" for folder in folders or {"src"}}


def expand(pattern):
    m = re.search(r"\{([^{}]*)\}", pattern)
    if not m:
        return [pattern]
    return [
        whole
        for part in m[1].split(",")
        for whole in expand(pattern[: m.start()] + part + pattern[m.end() :])
    ]


def joined(text):
    """A `[...]` that was wrapped onto lines, one item to a line, as one line."""
    return re.sub(
        r"(?m)^([ ]+[\w-]+:)\n[ ]+\[\n((?:[ ]+'[^'\n]*',?\n)+)[ ]+\]$",
        lambda m: f"{m[1]} [{' '.join(m[2].split())}]",
        text,
    )


def tasks(text):
    """The body of each task of a moon.yml, its file groups written out."""
    text = joined(re.sub(r"(?m)^\s*#.*\n", "", text))
    groups = re.search(r"(?m)^fileGroups:\n((?:[ ].*\n|\n)+)", text)
    named = dict(re.findall(r"(?m)^    ([\w-]+): \[(.*)\]$", groups[1])) if groups else {}
    body = re.search(r"(?m)^tasks:\n((?:[ ].*\n|\n)+)", text + "\n")
    parts = re.split(r"(?m)^    ([\w-]+):\n", body[1])[1:] if body else []
    return {
        name: re.sub(r"'@group\(([\w-]+)\)'", lambda m: named.get(m[1], m[0]), task)
        for name, task in zip(parts[::2], parts[1::2])
    }


def command(task):
    m = re.search(r"(?m)^        (?:command|script): ((?:.*\n)(?:         .*\n)*)", task)
    return m[1] if m else ""


def inputs(task):
    m = re.search(r"(?m)^        inputs: ?(?:&\w+ )?(\[.*\]|(?:\n            - .*)+)", task)
    return re.findall(r"'([^']+)'", m[1]) if m else []


def missing(directory, text, manifests):
    """Each `<project>:<task>: <file>` a task reads and does not name."""
    needed = {
        path
        for package in closure(directory, manifests)
        for path in read_files(package, manifests[package])
    }
    out = []
    for name, task in tasks(text).items():
        target = f"{directory}:{name}"
        if (
            target in WITHOUT
            or not READERS.search(command(task))
            or "runInCI: false" in task
            or "preset: 'server'" in task
        ):
            continue
        globs = [
            glob[1:].replace("**/", "*")
            for pattern in inputs(task)
            if pattern.startswith("/")
            for glob in expand(pattern)
        ]
        out += [
            f"{target}: {path}"
            for path in sorted(needed)
            if not any(fnmatch.fnmatchcase(path, glob) for glob in globs)
        ]
    return out


class PackageInputs(unittest.TestCase):
    def test_every_node_task_names_the_packages_it_builds_from(self):
        manifests, seen = packages(), 0
        for directory in manifests:
            config = ROOT / directory / "moon.yml"
            if config.exists() and closure(directory, manifests):
                seen += 1
                with self.subTest(project=directory):
                    self.assertEqual(
                        missing(directory, config.read_text(), manifests), []
                    )
        self.assertGreater(seen, 15)

    def test_no_brace_of_an_input_holds_a_slash(self):
        """`moon query` reads such a glob, but running the task fails on it."""
        for path in tracked("*/moon.yml"):
            for name, task in tasks((ROOT / path).read_text()).items():
                with self.subTest(task=f"{path}:{name}"):
                    for pattern in inputs(task):
                        self.assertNotRegex(pattern, r"\{[^}]*/")

    def test_a_task_left_out_imports_no_package(self):
        for target, folder in WITHOUT.items():
            directory, _, name = target.partition(":")
            with self.subTest(task=target):
                config = ROOT / directory / "moon.yml"
                if not config.exists():
                    self.skipTest(f"{directory} has no moon.yml in this tree")
                self.assertIn(name, tasks(config.read_text()))
                files = tracked(f"{directory}/{folder}/*.ts")
                self.assertTrue(files)
                for path in files:
                    self.assertNotIn("@kbve/", (ROOT / path).read_text(), path)


class Missing(unittest.TestCase):
    MANIFESTS = {
        "apps/a": {"name": "a", "dependencies": {"b": "workspace:*", "zod": "^4"}},
        "packages/b": {
            "name": "b",
            "exports": {".": "./src/index.ts", "./m": "./maps/m.mjs"},
            "dependencies": {"c": "workspace:*"},
            "devDependencies": {"d": "workspace:*"},
        },
        "packages/c": {"name": "c"},
        "packages/d": {"name": "d"},
    }

    def of(self, inputs, command="vitest run", groups=""):
        text = f"{groups}tasks:\n    test:\n        command: '{command}'\n{inputs}"
        return missing("apps/a", text, self.MANIFESTS)

    def test_no_inputs_or_only_its_own_miss_every_package(self):
        every = [
            "apps/a:test: packages/b/maps/x/x.ts",
            "apps/a:test: packages/b/package.json",
            "apps/a:test: packages/b/src/x/x.ts",
            "apps/a:test: packages/c/package.json",
            "apps/a:test: packages/c/src/x/x.ts",
        ]
        self.assertEqual(self.of(""), every)
        self.assertEqual(self.of("        inputs: ['src/**/*']\n"), every)

    def test_a_dependency_of_a_dependency_counts(self):
        self.assertEqual(
            self.of("        inputs:\n            - 'x'\n            - '/packages/b/**/*'\n"),
            ["apps/a:test: packages/c/package.json", "apps/a:test: packages/c/src/x/x.ts"],
        )

    def test_a_file_group_is_read(self):
        pattern = "/packages/{b,c}/{package.json,maps/**/*,src/**/*}"
        self.assertEqual(
            self.of(
                "        inputs: ['src/**/*', '@group(packages)']\n",
                groups=f"fileGroups:\n    packages: ['{pattern}']\n\n",
            ),
            [],
        )

    def test_a_rust_task_is_left_alone(self):
        self.assertEqual(self.of("", command="cargo test -p a"), [])

    def test_a_list_wrapped_onto_lines_is_read_like_one_line(self):
        groups = (
            "fileGroups:\n    packages:\n        [\n"
            "            '/packages/{b,c}/package.json',\n"
            "            '/packages/{b,c}/{maps,src}/**/*',\n"
            "        ]\n\n"
        )
        wrapped = "        inputs:\n            [\n                'src/**/*',\n                '@group(packages)',\n            ]\n"
        self.assertEqual(self.of(wrapped, groups=groups), [])
        # Only c is named, so what b reads is missing.
        some = groups.replace("{b,c}", "c")
        self.assertEqual(
            self.of(wrapped, groups=some),
            [
                "apps/a:test: packages/b/maps/x/x.ts",
                "apps/a:test: packages/b/package.json",
                "apps/a:test: packages/b/src/x/x.ts",
            ],
        )


class Workspace(unittest.TestCase):
    TEXT = (
        "# Members.\n"
        "packages:\n"
        "    - 'apps/*'\n"
        "    # A grouping is named.\n"
        '    - "apps/kbve/web"\n'
        "    - 'packages/**'\n"
        "    - '!packages/old'\n"
        "\n"
        "catalog:\n"
        "    - 'not/a/member'\n"
    )

    def test_the_entries_are_read_up_to_the_next_key(self):
        self.assertEqual(
            workspace(self.TEXT),
            ["apps/*", "apps/kbve/web", "packages/**", "!packages/old"],
        )

    def test_a_star_is_one_folder_and_a_bang_takes_one_out(self):
        entries = workspace(self.TEXT)
        listing = {d: listed(d, entries) for d in (
            "apps/arcade", "apps/kbve/web", "apps/kbve/desktop",
            "packages/npm/astro", "packages/old", "services/aria2",
        )}
        self.assertEqual(listing, {
            "apps/arcade": True,
            "apps/kbve/web": True,
            "apps/kbve/desktop": False,
            "packages/npm/astro": True,
            "packages/old": False,
            "services/aria2": False,
        })

    def test_a_file_without_the_list_names_nothing(self):
        self.assertEqual(workspace("catalog:\n    zod: ^4\n"), [])


class VitestCache(unittest.TestCase):
    """Vitest's own default is one folder at the repo root, which a starting
    suite can delete while another writes to it."""

    def test_every_config_names_its_own_folder(self):
        members = packages()
        configs = [
            path
            for path in tracked("*vitest.config.*")
            if path.rpartition("/")[0] in members
        ]
        self.assertTrue(configs)
        for path in configs:
            with self.subTest(config=path):
                self.assertIn(f"fsModuleCachePath: '{CACHE}'", (ROOT / path).read_text())

    def test_a_suite_without_a_config_names_it_on_the_command_line(self):
        members = packages()
        for path in tracked("*/moon.yml"):
            project = (ROOT / path).parent
            if path.rpartition("/")[0] not in members:
                continue
            for name, task in tasks((ROOT / path).read_text()).items():
                m = re.match(r"'vitest run\b([^'\n]*)'", command(task))
                if not m or f"--fsModuleCachePath {CACHE}" in m[1]:
                    continue
                root = re.search(r"--root (\S+)", m[1])
                config = re.search(r"--config (\S+)", m[1])
                file = Path(root[1] if root else ".") / (
                    config[1] if config else "vitest.config.ts"
                )
                with self.subTest(task=f"{path}:{name}"):
                    self.assertTrue((project / file).exists(), file)


if __name__ == "__main__":
    unittest.main()
