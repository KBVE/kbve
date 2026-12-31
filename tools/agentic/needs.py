"""Files a check reads that a fresh worktree does not have: ignored ones, and
those Git LFS leaves as pointers because .lfsconfig fetches none.

They are copied, never linked: a check that writes through a link would write
into another checkout.
"""

import hashlib
import os
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

PAK = "apps/rareicon/game/assets.pak"
# On the checkout's own disk, so that a rename puts a copy in place, and ignored.
PARTS = ".moon/cache/needs"
STALE = 3600
GAME = "apps/chuckrpg/game"


def quotes(text):
    return {w for _, w in re.findall(r"(['\"`])([\w/.-]+)\1", text)}


def with_fixtures(suite):
    """The text of a suite and of every *.fixture.ts it imports, or they do."""
    texts, todo = {}, [suite]
    while todo:
        file = todo.pop().resolve()
        if file not in texts and file.is_file():
            texts[file] = file.read_text(encoding="utf-8")
            fixtures = (w.removesuffix(".ts") for w in quotes(texts[file]))
            todo += [file.parent / f"{w}.ts" for w in fixtures if w.endswith(".fixture")]
    return "\n".join(texts.values())


def read_by_tests(top, game):
    """What the vitest suites under `game`/src read of its public/. A name a suite
    puts in at run time is any string it quotes, or any file if none of them fits."""
    found = set()
    for suite in (top / game / "src").rglob("*.test.ts"):
        text = with_fixtures(suite)
        quoted = quotes(text)
        for path in re.findall(r"\.\./(public/(?:[\w/.-]|\$\{[^}]*\})+)", text):
            fixed = re.split(r"\$\{[^}]*\}", path)
            if len(fixed) == 1:
                found.add(f"{game}/{path}")
                continue
            shape = re.compile("([\\w/.-]+)".join(map(re.escape, fixed)))
            files = (f.relative_to(top / game) for f in (top / game / "public").rglob("*"))
            fits = {f.as_posix(): shape.fullmatch(f.as_posix()) for f in files}
            fits = {f: set(m.groups()) for f, m in fits.items() if m}
            named = {f for f, words in fits.items() if words <= quoted}
            found |= {f"{game}/{f}" for f in named or fits}
    return sorted(found)


# test_needs.py holds this to the manifests and tests it is read from.
NEEDS = {
    "rareicon:game-check-wasm": [PAK],
    "rareicon:game-check-wasm-net": [PAK],
    "chuckrpg-game:test": read_by_tests(Path(__file__).resolve().parents[2], GAME),
}
MADE_BY = {PAK: "moon run rareicon:game-assets, in a checkout that has the art"}


class NotCopied(Exception):
    """Why a file that a source has was not copied, and what to do."""


def git(top, *args):
    return subprocess.run(["git", *args], cwd=top, capture_output=True, text=True)


def pointer(path):
    """The sha256 an LFS pointer names, or None for any other file."""
    with open(path, "rb") as f:
        head = f.read(200)
    if not head.startswith(b"version https://git-lfs"):
        return None
    found = re.search(rb"oid sha256:([0-9a-f]{64})", head)
    return found[1].decode() if found else None


def lacks(top, path):
    """None if the file is here, else the sha256 it must have, or "" for any."""
    file = top / path
    if file.exists():
        return pointer(file)
    ignored = git(top, "check-ignore", "-q", path).returncode == 0
    return "" if ignored else None


def missing(top, targets):
    """{path: sha256 or ""} of what the chosen checks need and lack."""
    found = {}
    for path in sorted({p for t in targets for p in NEEDS.get(t, ())}):
        oid = lacks(top, path)
        if oid is not None:
            found[path] = oid
    return found


def sources(top, path, oid):
    common = Path(
        git(top, "rev-parse", "--path-format=absolute", "--git-common-dir").stdout.strip()
    )
    if oid:
        yield common / "lfs/objects" / oid[:2] / oid[2:4] / oid
    if common.parent.resolve() != Path(top).resolve():
        yield common.parent / path


def settle(top, path):
    """The index holds the pointer's size, so `git status` would call the copy
    modified. Nothing is staged: git has just found the content the same."""
    tracked = git(top, "ls-files", "--error-unmatch", path).returncode == 0
    if tracked and git(top, "diff", "--quiet", "--", path).returncode == 0:
        git(top, "update-index", "--", path)


def varint(data, at):
    value = shift = 0
    while True:
        byte = data[at]
        value |= (byte & 0x7F) << shift
        at, shift = at + 1, shift + 7
        if byte < 0x80:
            return value, at


def whole_pack(path):
    """Whether a spritepack (crates/spritepack/src/lib.rs) is as long as its index says."""
    with open(path, "rb") as f:
        head = f.read(12)
        if len(head) < 12 or head[:4] != b"SPAK":
            return False
        size = int.from_bytes(head[8:], "little")
        index = f.read(size)
    try:
        count, at = varint(index, 0)
        end = 0
        for _ in range(count):
            name, at = varint(index, at)
            offset, at = varint(index, at + name)
            length, at = varint(index, at)
            _, at = varint(index, at)
            _, at = varint(index, at)
            end = max(end, offset + length)
    except IndexError:
        return False
    return at == size and os.path.getsize(path) == 12 + size + end


def new_part(top):
    """An empty file of this run's own; those that killed runs left are removed."""
    parts = top / PARTS
    parts.mkdir(parents=True, exist_ok=True)
    for old in parts.iterdir():
        try:
            if time.time() - old.stat().st_mtime > STALE:
                old.unlink()
        except FileNotFoundError:
            pass
    handle, name = tempfile.mkstemp(dir=parts)
    os.close(handle)
    # mkstemp makes it 0600; the copy is to have the mode any new file gets.
    mask = os.umask(0)
    os.umask(mask)
    os.chmod(name, 0o666 & ~mask)
    return Path(name)


def fetch(top, path, oid):
    """Copies the file from the LFS store or main checkout of this clone; the
    place it came from, or None. NotCopied if one has it and it did not arrive."""
    file = top / path
    why = None
    for source in sources(top, path, oid):
        part = None
        try:
            if not source.is_file() or not source.stat().st_size or pointer(source):
                continue
            part = new_part(top)
            shutil.copyfile(source, part)
            with open(part, "rb") as f:
                if oid and hashlib.file_digest(f, "sha256").hexdigest() != oid:
                    continue
            if path == PAK and not whole_pack(part):
                why = f"{source} is not a whole pack. To get one: {command(path)}"
                continue
            file.parent.mkdir(parents=True, exist_ok=True)
            os.replace(part, file)
        except OSError as e:
            why = f"Copying it from {source} failed: {e.strerror}. Fix that and run this again"
            continue
        finally:
            if part:
                part.unlink(missing_ok=True)
        settle(top, path)
        return source
    if why:
        raise NotCopied(why)
    return None


def command(path):
    return MADE_BY.get(path) or f"git lfs pull -I '{path}'"
