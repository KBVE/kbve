"""Checks the repo paths, `moon run` targets and old-repo links in docs pages against the tracked tree.

Frontmatter belongs to version-sync: only `source_path` is read from it, and `check --base` fails if it changed.
"""

import argparse
import fnmatch
import os
import re
import subprocess
import sys
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[2]
SECTIONS = ("project", "application", "guides", "gdd", "theory", "skills", "dashboard")
# Frozen generated reports, left to #145 item 9.
REPORTS = {f"docs/dashboard/{p}.mdx" for p in ("releases", "ci-health", "activity", "kanban-data")}
# Roots that pages still name though the tree no longer has them.
OLD_ROOTS = {".github"}

FENCE = re.compile(r"^\s*(```|~~~)")
CODE = re.compile(r"`([^`\n]+)`")
LINK = re.compile(r"\]\(([^)\s]+)\)")
PATH = re.compile(r"[\w.][\w./*-]*")
LINE_SUFFIX = re.compile(r":\d+(?:-\d+)?$")
MOON_RUN = re.compile(r"moon run((?:[ \t]+[\w.-]*:[\w-]+)+)")
# The repo's former home; github.com/kbve/kbve is where it lives now.
OLD_REPO = re.compile(r"gitlab\.com/kbve/workspace(?![\w-])", re.I)
SOURCE_PATH = re.compile(r"\s*(?:-\s+)?source_path:\s*['\"]?([^'\"#\s]+)")
ARCHIVED = re.compile(r"status:\s*['\"]?archived\b")
KEY = re.compile(r"\s*['\"]?([\w.-]+)['\"]?:(?:\s|$)(.*)")
BLOCK_ITEM = re.compile(r"\s*-\s+['\"]?([\w.-]+)")
# The file whose presence gives a project the toolchain.
TOOLCHAIN_FILES = {"rust": "Cargo.toml", "node": "package.json"}


def git(*args, root=ROOT):
    return subprocess.run(["git", *args], capture_output=True, text=True, check=True, cwd=root).stdout


def body_start(lines):
    if lines and lines[0].strip() == "---":
        for i in range(1, len(lines)):
            if lines[i].strip() == "---":
                return i + 1
    return 0


def frontmatter(text):
    lines = text.splitlines()
    return "\n".join(lines[: body_start(lines)])


def source_claims(lines):
    found = ((n, SOURCE_PATH.match(line)) for n, line in enumerate(lines, 1))
    return [(n, "source", m.group(1).rstrip("/")) for n, m in found if m]


def find_claims(text, roots):
    """(line, kind, claim) for each claim; body paths are read only outside fenced code.

    An archived page records where the code was, so it claims nothing.
    """
    lines = text.splitlines()
    start = body_start(lines)
    if any(ARCHIVED.match(line) for line in lines[:start]):
        return []
    out, fenced = source_claims(lines[:start]), False
    for n, line in enumerate(lines[start:], start + 1):
        if FENCE.match(line):
            fenced = not fenced
            continue
        out += [(n, "old-repo", m.group(0)) for m in OLD_REPO.finditer(line)]
        for m in MOON_RUN.finditer(line):
            out += [(n, "task", t) for t in m.group(1).split()]
        if fenced:
            continue
        for m in [*CODE.finditer(line), *LINK.finditer(line)]:
            token = LINE_SUFFIX.sub("", m.group(1).strip())
            if "/" in token and PATH.fullmatch(token) and token.split("/", 1)[0] in roots:
                out.append((n, "path", token.rstrip("/")))
    return out


class Tree:
    def __init__(self, files, tasks):
        self.files = set(files)
        self.dirs = {str(p) for f in self.files for p in PurePosixPath(f).parents} - {"."}
        self.roots = {f.split("/", 1)[0] for f in self.files if "/" in f} | OLD_ROOTS
        self.tasks = tasks

    def resolves(self, kind, claim):
        if kind == "path" and "*" in claim:
            return any(fnmatch.fnmatchcase(f, claim) or fnmatch.fnmatchcase(f, claim + "/*") for f in self.files)
        if kind in ("path", "source"):
            return claim in self.files or claim in self.dirs
        if kind == "task":
            project, task = claim.split(":", 1)
            if not project:
                return any(task in t for t in self.tasks.values())
            return task in self.tasks.get(project, ())
        return False


def meaningful(text):
    return [line for line in text.splitlines() if line.strip() and not line.lstrip().startswith("#")]


def nested(lines, key):
    """The lines indented under the first `key:` line of block-style YAML."""
    out, depth = [], None
    for line in lines:
        d = len(line) - len(line.lstrip())
        if depth is None:
            if line.strip() == f"{key}:":
                depth = d
        elif d > depth:
            out.append(line)
        else:
            break
    return out


def keys(lines):
    """Key to scalar value, for the least indented lines only."""
    if not lines:
        return {}
    top = min(len(line) - len(line.lstrip()) for line in lines)
    out = {}
    for line in lines:
        m = KEY.match(line)
        if m and len(line) - len(line.lstrip()) == top:
            out[m.group(1)] = m.group(2).strip().strip("'\"")
    return out


def words(value):
    """The names in a flow list such as `['a', 'b']`, without a trailing comment."""
    return set(re.findall(r"[\w.-]+", re.sub(r"\s#.*", "", value)))


def tag_list(lines):
    """The `tags:` of a moon.yml, written as a flow list or a block list."""
    return words(keys(lines).get("tags", "")) | {m[1] for m in map(BLOCK_ITEM.match, nested(lines, "tags")) if m}


def excluded(lines):
    """The inherited task names a moon.yml opts out of, by `workspace.inheritedTasks.exclude`."""
    opts = keys(nested(nested(lines, "workspace"), "inheritedTasks"))
    if set(opts) - {"exclude"}:
        raise ValueError(f"inheritedTasks {sorted(set(opts) - {'exclude'})[0]} is not read by claims.excluded")
    return words(opts.get("exclude", ""))


def inherits(when, folder, files, tags):
    """Whether a tasks file with these `inheritedBy` conditions reaches the project in `folder`.

    A file without conditions reaches every project. Conditions that moon has and this does not
    understand fail loudly, because ignoring one would hand its tasks to every project.
    """
    unknown = set(when) - {"file", "tag", "toolchain"}
    if unknown:
        raise ValueError(f"inheritedBy {sorted(unknown)[0]} is not read by claims.inherits")
    if when.get("toolchain", "rust") not in TOOLCHAIN_FILES:
        raise ValueError(f"inheritedBy toolchain {when['toolchain']} is not read by claims.inherits")
    return (
        ("file" not in when or f"{folder}/{when['file']}" in files)
        and ("tag" not in when or when["tag"] in tags)
        and ("toolchain" not in when or f"{folder}/{TOOLCHAIN_FILES[when['toolchain']]}" in files)
    )


def project_tasks(read_text, files):
    """Project id to task names, its own plus those `.moon/tasks` hands it by `inheritedBy`."""
    def read(p):
        return meaningful(read_text(p))

    sources = {path: pid for pid, path in keys(nested(read(".moon/workspace.yml"), "sources")).items()}
    inherited = []
    for f in sorted(files):
        if f.startswith(".moon/tasks/") and f.endswith(".yml"):
            lines = read(f)
            inherited.append((keys(nested(lines, "inheritedBy")), set(keys(nested(lines, "tasks")))))
    out = {}
    for f in files:
        path = PurePosixPath(f)
        if path.name != "moon.yml" or path.parent.name in ("", ".moon"):
            continue
        d = str(path.parent)
        lines = read(f)
        tags = tag_list(lines)
        given = set().union(*(names for when, names in inherited if inherits(when, d, files, tags)))
        tasks = set(keys(nested(lines, "tasks"))) | (given - excluded(lines))
        out[keys(lines).get("id") or sources.get(d) or path.parent.name] = tasks
    return out


def load_tree(root=ROOT):
    files = {f for f in git("ls-files", "-z", root=root).split("\0") if f}
    return Tree(files, project_tasks(lambda p: (root / p).read_text(), files))


def blobs(rev, paths, root=ROOT):
    """Path to text for files at a revision, read by one git process."""
    names = "".join(f"{rev}:{p}\n" for p in paths).encode()
    out = subprocess.run(["git", "cat-file", "--batch"], input=names, capture_output=True, check=True, cwd=root).stdout
    texts, at = {}, 0
    for p in paths:
        end = out.index(b"\n", at)
        size = int(out[at:end].rsplit(b" ", 1)[1])
        texts[p] = out[end + 1 : end + 1 + size].decode()
        at = end + size + 2
    return texts


def load_tree_at(rev, root=ROOT):
    files = {f for f in git("ls-tree", "-r", "-z", "--name-only", rev, root=root).split("\0") if f}
    wanted = sorted(f for f in files if f.startswith(".moon/") or PurePosixPath(f).name == "moon.yml")
    return Tree(files, project_tasks(blobs(rev, wanted, root).__getitem__, files))


def hand_written(tree):
    return sorted(
        f
        for f in tree.files
        if f.split("/")[:2] in [["docs", s] for s in SECTIONS] and f.endswith((".md", ".mdx")) and f not in REPORTS
    )


def report(tree, root=ROOT):
    for page in hand_written(tree):
        for n, kind, claim in find_claims((root / page).read_text(), tree.roots):
            print(f"{page}:{n} {kind} {claim} {'ok' if tree.resolves(kind, claim) else 'unresolved'}")
    return 0


def body(text):
    lines = text.splitlines()
    return "\n".join(lines[body_start(lines) :])


def last_body_commit(page, root=ROOT):
    """`hash date` of the newest commit that changed the page below its frontmatter."""
    for line in git("log", "--format=%H %h %as", "--", page, root=root).splitlines():
        full, short, date = line.split()
        now = subprocess.run(["git", "show", f"{full}:{page}"], capture_output=True, text=True, cwd=root)
        was = subprocess.run(["git", "show", f"{full}^:{page}"], capture_output=True, text=True, cwd=root)
        if now.returncode or was.returncode or body(now.stdout) != body(was.stdout):
            return f"{short} {date}"
    return "untracked"


def census(tree, root=ROOT):
    """Markdown: claims per section, then each page with an unresolved claim."""
    sections, stale = {}, {}
    for page in hand_written(tree):
        found = find_claims((root / page).read_text(), tree.roots)
        bad = [(n, kind, claim) for n, kind, claim in found if not tree.resolves(kind, claim)]
        row = sections.setdefault(page.split("/")[1], [0, 0, 0, 0])
        row[0] += 1
        row[1] += bool(found)
        row[2] += len(found)
        row[3] += len(bad)
        if bad:
            stale[page] = bad
    out = [
        "# docs census",
        "",
        "Written by `moon run docs-claims:census`; regenerate it rather than edit it.",
        "",
        "| Section | Pages | With claims | Claims | Unresolved |",
        "| --- | ---: | ---: | ---: | ---: |",
        *(f"| `{s}` | {a} | {b} | {c} | {d} |" for s, (a, b, c, d) in sorted(sections.items())),
        "",
        "Archived pages and the frozen dashboard reports claim nothing.",
        "",
        "## Unresolved",
    ]
    if not stale:
        out += ["", "None."]
    for page, bad in stale.items():
        out += ["", f"### `{page}`", "", f"Last body commit: {last_body_commit(page, root)}.", ""]
        out += [f"- `:{n}` {kind} `{claim}`" for n, kind, claim in bad]
    print("\n".join(out))
    return 0


def check(pages, tree, base=None, root=ROOT):
    if base is not None:
        git("rev-parse", "--verify", f"{base}^{{commit}}", root=root)
    failed = False
    for page in pages:
        rel = Path(page).resolve().relative_to(root.resolve()).as_posix()
        text = (root / rel).read_text()
        for n, kind, claim in find_claims(text, tree.roots):
            if not tree.resolves(kind, claim):
                print(f"{rel}:{n} {kind} {claim} unresolved")
                failed = True
        if base is not None:
            old = subprocess.run(["git", "show", f"{base}:{rel}"], capture_output=True, text=True, cwd=root)
            if old.returncode == 0 and frontmatter(old.stdout) != frontmatter(text):
                print(f"{rel}: frontmatter differs from {base}")
                failed = True
    return 1 if failed else 0


def changed_pages(base, tree, root=ROOT):
    """(page, its path at base or None) for each hand-written page the working tree changes."""
    fields = iter(git("diff", "--name-status", "-z", "-M", "--diff-filter=AMR", base, "--", "docs", root=root).split("\0"))
    pages = set(hand_written(tree))
    for status in fields:
        if not status:
            break
        path = next(fields)
        old = None if status == "A" else path
        if status.startswith("R"):
            path = next(fields)
        if path in pages:
            yield path, old


def changed(base, tree, root=ROOT):
    """Fails on unresolved claims, but for those a page already made, unresolved, at base."""
    git("rev-parse", "--verify", f"{base}^{{commit}}", root=root)
    was = load_tree_at(base, root)
    roots = tree.roots | was.roots
    failed = False
    for page, old in changed_pages(base, tree, root):
        before = find_claims(git("show", f"{base}:{old}", root=root), roots) if old else []
        known = {(kind, claim) for _, kind, claim in before if not was.resolves(kind, claim)}
        for n, kind, claim in find_claims((root / page).read_text(), roots):
            if (kind, claim) not in known and not tree.resolves(kind, claim):
                print(f"{page}:{n} {kind} {claim} unresolved")
                failed = True
    return 1 if failed else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="mode", required=True)
    sub.add_parser("report")
    sub.add_parser("census")
    c = sub.add_parser("check")
    c.add_argument("--page", action="append", required=True)
    c.add_argument("--base")
    task = sub.add_parser("task-check")
    task.add_argument("--page", action="append")
    task.add_argument("--base")
    d = sub.add_parser("changed")
    d.add_argument("--base", required=True)
    args = ap.parse_args(argv)
    if args.mode == "task-check":
        if args.page:
            return check(args.page, load_tree(), args.base)
        if args.base is not None:
            task.error("--base requires --page")
        ref = os.environ.get("GITHUB_BASE_REF")
        if not ref:
            print("docs-claims: no pull request base to compare with")
            return 0
        try:
            base = git("merge-base", f"origin/{ref}", "HEAD").strip()
        except subprocess.CalledProcessError:
            print(
                f"docs-claims: no common ancestor with origin/{ref}; fetch its history",
                file=sys.stderr,
            )
            return 1
        return changed(base, load_tree())
    tree = load_tree()
    if args.mode == "report":
        return report(tree)
    if args.mode == "census":
        return census(tree)
    if args.mode == "changed":
        return changed(args.base, tree)
    return check(args.page, tree, args.base)


if __name__ == "__main__":
    sys.exit(main())
