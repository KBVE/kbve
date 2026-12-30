# /// script
# requires-python = ">=3.11"
# ///
"""Screens the folders public.toml lists for anything that must never be published.

This was the GitLab monorepo's public mirror: a folder was private until public.toml
listed it, and a file in it until reviewed/<repo>.txt held the sha256 a person read.
This repository is public as a whole, so nothing is withheld by omission here and
there is no mirror to publish to. What carries over is the screen. `plan` reads each
listed folder, from git (--rev) or from the checkout (--tree), and fails when a file
trips a rule in the guard table of public.toml, is not in the reviewed list, or has
changed since it was. The git-mirror:check task runs it over the checkout.

`build` writes the folders as static bare git repos and `--files` writes the index.json
the kbve.com /git pages read. That is the mirror's output; nothing in this repository
runs it. It stays, with the tests that hold it to the same screen, so the output is
unchanged for whoever still serves it. See README.md.
"""
import argparse
import fnmatch
import gzip
import hashlib
import io
import json
import math
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ALLOWLIST = Path(__file__).with_name("public.toml")
LICENSES = Path(__file__).with_name("licenses")
REVIEWED = Path(__file__).with_name("reviewed")
MOON = Path(__file__).with_name("moon.yml")
NAMESPACE = "kbve"
# A dumb clone makes three requests per pack, so the count is capped.
MAX_PACKS = 20
SKIP_DIRS = {"node_modules", "target", "dist"}
REPO_NAME = re.compile(r"^[a-z0-9][a-z0-9-]*$")


def identity():
    """The author of every snapshot. Fixed, and with the upstream commit's own date,
    so a rebuild of the same upstream commit produces the same sha and a re-run never
    adds a commit. The address is a placeholder: a build that serves the history sets
    GIT_MIRROR_NAME and GIT_MIRROR_EMAIL to the identity it should carry."""
    name = os.environ.get("GIT_MIRROR_NAME", "KBVE")
    email = os.environ.get("GIT_MIRROR_EMAIL", "mirror@example.invalid")
    return {"GIT_AUTHOR_NAME": name, "GIT_AUTHOR_EMAIL": email,
            "GIT_COMMITTER_NAME": name, "GIT_COMMITTER_EMAIL": email}


# The host's git config, hooks and attributes must not reach the builder: any
# of them could rewrite what goes out after it was screened.
QUIET_GIT = {"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
             "GIT_ATTR_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0",
             "GIT_CONFIG_COUNT": "3",
             # The carried copy belongs to the image's runtime user, not the builder.
             "GIT_CONFIG_KEY_0": "safe.directory", "GIT_CONFIG_VALUE_0": "*",
             # `tidy` does the repacking. A fetch also starts git's own background
             # maintenance, which newer git uses to merge the small packs behind the
             # builder's back, so what is served would depend on the git that built it.
             "GIT_CONFIG_KEY_1": "maintenance.auto", "GIT_CONFIG_VALUE_1": "false",
             "GIT_CONFIG_KEY_2": "gc.auto", "GIT_CONFIG_VALUE_2": "0"}
# Values, not names: `token` and `password` are field names all over the
# protos, so only shapes a real credential takes are matched.
SECRETS = {name: re.compile(rx) for name, rx in {
    "private key": r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY",
    "aws key": r"\b(AKIA|ASIA)[0-9A-Z]{16}\b",
    "github token": r"\bgh[pousr]_[A-Za-z0-9]{36,}|\bgithub_pat_[A-Za-z0-9_]{40,}",
    "gitlab token": r"\bgl(pat|dt|rt|cbt|ptt|ft|imt|agent|oas|soat)-[A-Za-z0-9_-]{20,}",
    "slack token": r"\bxox[abposr]-[A-Za-z0-9-]{10,}",
    "llm api key": r"\bsk-(ant-|proj-|or-)?[A-Za-z0-9_-]{32,}|\bgsk_[A-Za-z0-9]{40,}",
    "google key": r"\bAIza[0-9A-Za-z_-]{35}",
    "stripe key": r"\b[rs]k_(live|test)_[0-9A-Za-z]{20,}",
    "npm token": r"\bnpm_[A-Za-z0-9]{36}",
    "huggingface token": r"\bhf_[A-Za-z0-9]{30,}",
    "supabase key": r"\bsb_(secret|publishable)_[A-Za-z0-9_-]{16,}|\bsbp_[0-9a-f]{40}",
    "age key": r"AGE-SECRET-KEY-1[0-9A-Z]{50,}",
    "discord token": r"\b[MNO][A-Za-z0-9_-]{23,27}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,40}",
    "jwt": r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    "credential in url": r"\b[a-z][a-z0-9+.-]*://[^/\s:@'\"]+:[^/\s@'\"]+@",
    "assigned secret": r"(?i)\b(password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key)\w*"
                       r"\s*[:=]\s*[\"']?(?=[^\s\"';,]*[A-Za-z])(?=[^\s\"';,]*\d)[^\s\"';,]{8,}",
    "long hex": r"\b[0-9a-fA-F]{32,}\b",
    "email address": r"\b[A-Za-z0-9._%+-]+@(?!example\.(com|org|net)\b)"
                     r"[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}\b",
}.items()}
TOKENISH = re.compile(r"[A-Za-z0-9+/_=-]{32,}")


def random_looking(text):
    """A long run of upper, lower and digits whose characters are near-uniform."""
    for run in TOKENISH.findall(text):
        if not (re.search(r"[a-z]", run) and re.search(r"[A-Z]", run) and re.search(r"\d", run)):
            continue
        n = len(run)
        if -sum(c / n * math.log2(c / n) for c in Counter(run).values()) >= 4.0:
            return True
    return False


def run_git(*args, env=None, cwd=None, data=None):
    return subprocess.run(["git", *args], cwd=cwd or ROOT, env={**(env or os.environ), **QUIET_GIT},
                          input=data, capture_output=True, check=False)


def git(*args, **kw):
    out = run_git(*args, **kw)
    if out.returncode:
        sys.exit(f"git {' '.join(args)}: {out.stderr.decode().strip()}")
    return out.stdout


def main_ref(bare):
    out = run_git("rev-parse", "-q", "--verify", "refs/heads/main", cwd=bare)
    return out.stdout.decode().strip() if out.returncode == 0 else ""


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def load():
    doc = tomllib.loads(ALLOWLIST.read_text())
    guard = doc["guard"]
    guard["deny_content"] = [re.compile(rx) for rx in guard["deny_content"]]
    guard["deny_paths"] = [p.lower() for p in guard["deny_paths"]]
    roots = {r.lower() for r in guard["deny_roots"]}
    seen = set()
    for e in doc["mirror"]:
        if not REPO_NAME.match(e["repo"]) or e["repo"] in seen:
            sys.exit(f"public.toml: bad or repeated repo name {e['repo']!r}")
        seen.add(e["repo"])
        parts = e["path"].strip("/").split("/")
        if (not parts[0] or any(p in ("", ".", "..") or p.startswith(".") for p in parts)
                or parts[0].lower() in roots):
            sys.exit(f"public.toml: {e['repo']}: path {e['path']!r} may not be published")
        e["path"] = "/".join(parts)
        if e.get("license") and not (LICENSES / f"{e['license']}.txt").is_file():
            sys.exit(f"public.toml: {e['repo']}: no licenses/{e['license']}.txt")
    return doc["mirror"], guard


def reviewed(entry):
    """path -> sha256 of the bytes a person read."""
    f = REVIEWED / f"{entry['repo']}.txt"
    if not f.exists():
        return {}
    # A line without a digest counts as unread, so a stale list fails closed.
    pairs = (line.split("  ", 1) for line in f.read_text().split("\n"))
    return {p[1]: p[0] for p in pairs if len(p) == 2 and re.fullmatch(r"[0-9a-f]{64}", p[0])}


def excluded(entry, rel):
    return any(fnmatch.fnmatch(rel, pat) for pat in entry.get("exclude", []))


def denied_name(guard, rel):
    parts = rel.lower().split("/")
    if any(p.startswith(".") for p in parts):
        return "hidden file"
    if any(fnmatch.fnmatch(p, pat) for p in parts for pat in guard["deny_paths"]):
        return "denied file name"
    return None


def scan(guard, data):
    if len(data) > guard["max_bytes"]:
        return f"{len(data)} bytes"
    if b"\0" in data[:8192]:
        return "binary"
    text = data.decode("utf-8", "replace")
    return (next((n for n, rx in SECRETS.items() if rx.search(text)), None)
            or ("random-looking string" if random_looking(text) else None)
            or next((f"matches {rx.pattern}" for rx in guard["deny_content"] if rx.search(text)), None))


def screen(entry, src, guard):
    """Splits the folder into (rel, mode, bytes) that may go out and (rel, why) held back.

    The bytes returned are the ones published, so nothing is read twice."""
    known = reviewed(entry)
    keep, held = [], []
    for rel, mode in src.files(entry):
        data = None
        why = None if mode in ("100644", "100755") else f"mode {mode}"
        why = why or denied_name(guard, rel)
        if not why:
            data = src.read(entry, rel)
            why = scan(guard, data)
        if not why and rel not in known:
            why = "not reviewed"
        elif not why and known[rel] != sha256(data):
            why = "changed since review"
        if why:
            held.append((rel, why))
        else:
            keep.append((rel, mode, data))
    return keep, held


class GitSource:
    def __init__(self, rev):
        self.rev = git("rev-parse", "--verify", f"{rev}^{{commit}}").decode().strip()
        self.label = self.rev[:9]

    def files(self, entry):
        raw = git("ls-tree", "-r", "-z", "--full-tree", self.rev, "--", entry["path"])
        out = []
        for rec in filter(None, raw.split(b"\0")):
            meta, name = rec.split(b"\t", 1)
            mode, kind, _ = meta.split()
            rel = name.decode()[len(entry["path"]) + 1:]
            if not excluded(entry, rel):
                out.append((rel, mode.decode() if kind == b"blob" else kind.decode()))
        return out

    def upstream(self, entry):
        log = git("log", "-1", "--format=%H%x00%cI", self.rev, "--", entry["path"]).decode().strip()
        if not log:
            sys.exit(f"{entry['repo']}: {entry['path']} has no history at {self.rev}")
        return log.split("\0")

    # Raw blob bytes: cat-file applies no attributes, filters or substitutions.
    def read(self, entry, rel):
        return git("cat-file", "blob", f"{self.rev}:{entry['path']}/{rel}")


# Image builds get a checkout without .git, so the commit is handed in and the
# tree is read from disk.
class TreeSource:
    def __init__(self, sha, date):
        self.sha, self.date, self.label = sha, date, "working tree"

    def files(self, entry):
        base = ROOT / entry["path"]
        real = base.resolve()
        out = []
        for f in base.rglob("*"):
            rel = f.relative_to(base).as_posix()
            if any(p in SKIP_DIRS for p in rel.split("/")[:-1]) or excluded(entry, rel):
                continue
            if f.is_symlink():
                out.append((rel, "120000"))
            elif f.is_file() and f.resolve().is_relative_to(real):
                out.append((rel, "100755" if os.access(f, os.X_OK) else "100644"))
        return sorted(out, key=lambda f: f[0].encode())

    def upstream(self, entry):
        return self.sha, self.date

    def read(self, entry, rel):
        return (ROOT / entry["path"] / rel).read_bytes()


def readme(entry):
    lic = entry.get("license")
    return (f"# {NAMESPACE}/{entry['repo']}\n\n{entry.get('description', '')}\n\n"
            "Read-only mirror of one folder of the KBVE monorepo. Each commit is a\n"
            "snapshot; its `Upstream:` trailer names the source commit.\n\n"
            f"Clone: `git clone https://kbve.com/git/{NAMESPACE}/{entry['repo']}.git`\n\n"
            f"License: {lic + ' (see LICENSE)' if lic else 'not yet chosen; all rights reserved'}.\n")


def public_name(rel):
    return "SOURCE.md" if rel == "README.md" else rel


def published(bare, head):
    """public path -> (mode, bytes) of the last snapshot, read from our own objects."""
    if not head:
        return {}
    out = {}
    for rec in filter(None, git("ls-tree", "-r", "-z", head, cwd=bare).split(b"\0")):
        meta, name = rec.split(b"\t", 1)
        mode, kind, oid = meta.split()
        if kind == b"blob":
            out[name.decode()] = (mode.decode(), git("cat-file", "blob", oid.decode(), cwd=bare))
    return out


def carry_in(kept, bare):
    """The previous copy's packs, re-indexed under the same names, and its main:
    its config, hooks and any files beside them stay behind."""
    git("init", "--bare", "-q", "-b", "main", str(bare))
    if kept and (kept / "HEAD").is_file():
        for pack in sorted((kept / "objects/pack").glob("pack-*.pack")):
            if pack.is_file() and not pack.is_symlink():
                git("index-pack", "--stdin", cwd=bare, data=pack.read_bytes())
        git("-c", "protocol.file.allow=always", "fetch", "-q", "--no-tags",
            kept.resolve().as_uri(), "+refs/heads/main:refs/heads/main", cwd=bare)


def audit(entry, bare):
    """A secret already in public history cannot be taken back, so it stops the build."""
    if not main_ref(bare):
        return
    objects = git("rev-list", "--objects", "refs/heads/main", cwd=bare).decode().split("\n")
    for oid in (line.split(" ", 1)[0] for line in objects if line):
        if git("cat-file", "-t", oid, cwd=bare).strip() != b"blob":
            continue
        text = git("cat-file", "blob", oid, cwd=bare).decode("utf-8", "replace")
        hit = next((n for n, rx in SECRETS.items() if rx.search(text)), None)
        if hit:
            sys.exit(f"{entry['repo']}: published history already holds a {hit} "
                     f"(blob {oid}); rotate it and rebuild without --carry")


def oversharing(bare):
    """Whether a pack holds an object main does not reach."""
    listed = git("cat-file", "--batch-all-objects", "--batch-check=%(objectname)", cwd=bare)
    reached = git("rev-list", "--objects", "refs/heads/main", cwd=bare)
    return bool(set(listed.split()) - {line.split(b" ", 1)[0] for line in reached.splitlines()})


def tidy(bare):
    for extra in ("hooks", "info/exclude", "logs", "index", "FETCH_HEAD", "ORIG_HEAD"):
        p = bare / extra
        shutil.rmtree(p) if p.is_dir() else p.unlink(missing_ok=True)
    git("reflog", "expire", "--expire=now", "--all", cwd=bare)
    git("prune", "--expire=now", cwd=bare)
    git("repack", "-dq", cwd=bare)
    git("prune-packed", cwd=bare)
    # Rewriting every pack makes each pull fetch the whole repo again.
    if len(list((bare / "objects/pack").glob("*.pack"))) > MAX_PACKS or oversharing(bare):
        git("repack", "-adq", "--no-write-bitmap-index", cwd=bare)
    git("update-server-info", cwd=bare)
    # A dumb clone asks for these after its first loose-object miss. macOS
    # curl over HTTP/2 corrupts the shared connection on that second 404 and
    # the clone hangs, so both exist, empty, meaning "no alternates".
    for name in ("alternates", "http-alternates"):
        (bare / "objects" / "info" / name).write_bytes(b"")


def build(entry, src, out, guard, carry=None):
    keep, held = screen(entry, src, guard)
    sha, date = src.upstream(entry)
    bare = out / NAMESPACE / f"{entry['repo']}.git"
    if not bare.exists():
        bare.parent.mkdir(parents=True, exist_ok=True)
        carry_in(carry and carry / NAMESPACE / f"{entry['repo']}.git", bare)
    audit(entry, bare)
    head = main_ref(bare)
    # A reviewed file edited since keeps its last public version until the
    # edit is read, rather than vanishing from the copy.
    before, known = published(bare, head), reviewed(entry)
    for rel, why in held:
        old = before.get(public_name(rel))
        if why == "changed since review" and old and sha256(old[1]) == known.get(rel):
            keep.append((rel, old[0], old[1]))
            print(f"{entry['repo']}: kept the reviewed version of {rel}")
        else:
            print(f"{entry['repo']}: held back {rel}: {why}")
    if not keep:
        sys.exit(f"{entry['repo']}: nothing under {entry['path']} may be published")
    with tempfile.TemporaryDirectory() as tmp:
        tree_dir = Path(tmp) / "src"
        for rel, mode, data in keep:
            f = tree_dir / public_name(rel)
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
            f.chmod(0o755 if mode == "100755" else 0o644)
        if entry.get("license"):
            shutil.copy(LICENSES / f"{entry['license']}.txt", tree_dir / "LICENSE")
        (tree_dir / "README.md").write_text(readme(entry))
        env = {**os.environ, **identity(), "GIT_DIR": str(bare),
               "GIT_WORK_TREE": str(tree_dir), "GIT_INDEX_FILE": str(Path(tmp) / "index"),
               "GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date}
        git("add", "-A", ".", env=env, cwd=tree_dir)
        tree = git("write-tree", env=env, cwd=tree_dir).decode().strip()
    if head and git("rev-parse", f"{head}^{{tree}}", cwd=bare).decode().strip() == tree:
        tidy(bare)
        print(f"{entry['repo']}: unchanged at {head[:9]}")
        return
    msg = f"snapshot of {entry['path']}\n\nUpstream: {sha}\n"
    parent = ["-p", head] if head else []
    commit = git("commit-tree", tree, *parent, env={**os.environ, **identity(),
                 "GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date},
                 cwd=bare, data=msg.encode()).decode().strip()
    git("update-ref", "refs/heads/main", commit, *([head] if head else []), cwd=bare)
    tidy(bare)
    print(f"{entry['repo']}: {commit[:9]} from upstream {sha[:9]}")


def export(entry, bare, root):
    """The published tree as plain files, read back out of the commit a clone
    gets, so the site's pages and /api/proto show those bytes and no others."""
    head = main_ref(bare)
    dest = root / NAMESPACE / entry["repo"]
    if dest.exists():
        shutil.rmtree(dest)
    files = []
    listing = git("ls-tree", "-r", "-z", "--long", head, cwd=bare).decode()
    for line in filter(None, listing.split("\0")):
        meta, rel = line.split("\t", 1)
        mode, kind, oid, size = meta.split()
        if kind != "blob" or mode not in ("100644", "100755"):
            sys.exit(f"{entry['repo']}: published tree holds {kind} {mode} at {rel}")
        f = dest / rel
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(git("cat-file", "blob", oid, cwd=bare))
        files.append({"path": rel, "size": int(size)})
    body = git("log", "-1", "--format=%cI%n%B", head, cwd=bare).decode()
    upstream = re.search(r"^Upstream: (\w+)$", body, re.M)
    history, changed = snapshots(bare, head)
    for f in files:
        f["changed"] = changed.get(f["path"])
    archive(entry, bare, head, dest)
    return {"repo": entry["repo"], "path": entry["path"],
            "description": entry.get("description", ""),
            "license": entry.get("license"), "head": head,
            "date": body.split("\n", 1)[0],
            "upstream": upstream and upstream.group(1),
            "archive": f"{entry['repo']}.tar.gz",
            "history": history[:HISTORY],
            "files": sorted(files, key=lambda f: f["path"].encode())}


HISTORY = 50


def snapshots(bare, head):
    """Every snapshot newest first, with what it changed, and for each file the
    snapshot that last changed it. Read from the published history, so a page
    never names a commit a clone does not have."""
    log = git("-c", "core.quotePath=false", "log", "--no-renames", "--name-status",
              "--format=%x1e%H%x1f%cI%x1f%(trailers:key=Upstream,valueonly,separator=%x2C)",
              head, cwd=bare).decode()
    history, changed = [], {}
    for record in filter(None, log.split("\x1e")):
        header, _, rest = record.partition("\n")
        sha, date, upstream = header.split("\x1f")
        counts = Counter()
        for line in filter(None, rest.splitlines()):
            status, path = line.split("\t", 1)
            counts[status[0]] += 1
            changed.setdefault(path, {"sha": sha, "date": date})
        history.append({"sha": sha, "date": date, "upstream": upstream.strip() or None,
                        "added": counts["A"], "modified": counts["M"], "deleted": counts["D"]})
    return history, changed


def archive(entry, bare, head, dest):
    """The tree as a tarball beside the bare repo, for readers without git. Built
    from the bytes export just wrote, with fixed owners and the snapshot's own
    time, so the same snapshot always gives the same file."""
    when = int(git("log", "-1", "--format=%ct", head, cwd=bare).decode().strip())
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.PAX_FORMAT) as tar:
        for f in sorted(p for p in dest.rglob("*") if p.is_file()):
            rel = f.relative_to(dest).as_posix()
            info = tarfile.TarInfo(f"{entry['repo']}/{rel}")
            data = f.read_bytes()
            info.size, info.mtime, info.mode = len(data), when, 0o644
            tar.addfile(info, io.BytesIO(data))
    out = bare.with_name(f"{entry['repo']}.tar.gz")
    with open(out, "wb") as fh, gzip.GzipFile(fileobj=fh, mode="wb", mtime=0, filename="") as gz:
        gz.write(raw.getvalue())


def check_inputs(entries):
    """The check task has to watch every listed folder, or a change there would go unscreened."""
    text = MOON.read_text()
    missing = [e["path"] for e in entries if f"/{e['path']}/**/*" not in text]
    if missing:
        sys.exit(f"moon.yml does not list {', '.join(missing)} as a task input; "
                 "a change there would go unscreened")


def main():
    p = argparse.ArgumentParser(description="Screen the folders public.toml lists; "
                                            "build writes them as static git repos.")
    p.add_argument("command", choices=["plan", "review", "build"],
                   help="plan: list and screen, fail on anything held back; "
                        "review: record the current bytes as read by a person; build: write the repos")
    p.add_argument("--rev", default="HEAD")
    p.add_argument("--out", default=str(ROOT / "dist" / "git-mirror"),
                   help="build: static root; served as kbve.com/git/")
    p.add_argument("--repo", action="append", help="limit to these repos")
    p.add_argument("--carry", help="previous static root; listed repos continue from it")
    p.add_argument("--tree", nargs=2, metavar=("SHA", "DATE"),
                   help="read the working tree, attributed to this commit")
    p.add_argument("--files", help="build: also write each published tree here, "
                                   "with index.json, for the site to read")
    a = p.parse_args()
    src = TreeSource(*a.tree) if a.tree else GitSource(a.rev)
    entries, guard = load()
    entries = [e for e in entries if not a.repo or e["repo"] in a.repo]
    failed = False
    index = []
    for e in entries:
        if a.command == "build":
            build(e, src, Path(a.out), guard, Path(a.carry) if a.carry else None)
            if a.files:
                index.append(export(e, Path(a.out) / NAMESPACE / f"{e['repo']}.git", Path(a.files)))
            continue
        keep, held = screen(e, src, guard)
        print(f"{NAMESPACE}/{e['repo']} <- {e['path']} @ {src.label} "
              f"({len(keep)} published, {len(held)} held back, license: {e.get('license') or 'none'})")
        for rel, mode, _ in keep:
            print(f"  {mode} {rel}")
        for rel, why in held:
            print(f"  HELD {rel}: {why}")
        if a.command == "review":
            others = [r for r, why in held if why not in ("not reviewed", "changed since review")]
            if others:
                sys.exit(f"{e['repo']}: fix or exclude before review: {', '.join(others)}")
            names = sorted([r for r, *_ in keep] + [r for r, _ in held], key=str.encode)
            REVIEWED.mkdir(exist_ok=True)
            (REVIEWED / f"{e['repo']}.txt").write_text(
                "".join(f"{sha256(src.read(e, rel))}  {rel}\n" for rel in names))
            print(f"{e['repo']}: {len(held)} newly reviewed")
        failed |= bool(held) and a.command == "plan"
    if a.command == "plan":
        check_inputs(entries)
    if a.files:
        Path(a.files, NAMESPACE).mkdir(parents=True, exist_ok=True)
        Path(a.files, NAMESPACE, "index.json").write_text(json.dumps(index, indent=2) + "\n")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
