"""Checks the license, version and URL baseline of every plugin under one folder.

On GitLab the folder was unreal/ at the repository root. The plugins here are in
packages/unreal and nothing is at unreal/, so the folder is a --root, and with no
--root the check skips, and says so, while unreal/ is not in the checkout.
"""

import argparse
import json
import re
import sys
import tomllib
from functools import partial
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Where the plugins are when --root does not say, from the repository root.
UNREAL = Path("unreal")
MIRRORS = Path("tools/git-mirror/public.toml")

# The project the plugins build in, not a plugin.
HOST = "Cleanroom"

# Plugins the owner has not settled a license for yet, with why.
UNLICENSED = {"KBVEROWS": "its types mirror the third-party OWS plugin"}

# Plugins written outside KBVE, which keep their owner's license.
THIRD_PARTY = {"Agones"}

# Plugins whose descriptor Version is not tied to version.toml yet, with why.
VERSION_HELD = {
    "KBVEULID": "listed in tools/git-mirror/public.toml, so a change waits for its git-mirror review",
    **dict.fromkeys(
        ("KBVESQLite", "KBVETinyBVH", "KBVEXXHash", "KBVEYYJson", "KBVEZstd"),
        "a change to the vendored wrappers is pending",
    ),
}

# The license every other plugin carries as its LICENSE, byte for byte, from the
# repository root.
SUL = Path("tools/git-mirror/licenses/SUL.txt")

# Plugins whose console variables must not reach a shipping build.
NO_SHIPPING_CVARS = {"KBVEMover"}

# The repository is public on GitHub, so the address that points nowhere for a
# reader is the private GitLab one.
OLD_URL = re.compile(rb"gitlab\.com[/:]kbve(?![\w-])", re.IGNORECASE)
CVAR = re.compile(r"\b(?:FAuto|TAuto)Console\w+")
DIRECTIVE = re.compile(r"\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)")
NOT_SHIPPING = re.compile(r"!\s*UE_BUILD_SHIPPING\s*(?://.*)?")
SKIPPED_DIRS = {"ThirdParty", "Binaries", "Intermediate", "Saved", "DerivedDataCache"}


def own_files(plugin):
    for path in sorted(plugin.rglob("*")):
        if path.is_file() and not SKIPPED_DIRS & set(path.relative_to(plugin).parts):
            yield path


def check_license(plugin, sul):
    path = plugin / "LICENSE"
    present = path.is_file() and path.read_text("utf-8").strip()
    if plugin.name in UNLICENSED:
        if present:
            yield "has a LICENSE, so drop it from UNLICENSED"
    elif not present:
        yield "no LICENSE"
    elif plugin.name not in THIRD_PARTY and path.read_bytes() != sul:
        yield f"LICENSE differs from {SUL.as_posix()}"


def version_number(version):
    """The engine compares Version as one int32, so 1.2.3 is 1002003."""
    match = re.fullmatch(r"(\d{1,3})\.(\d{1,3})\.(\d{1,3})", str(version))
    if not match:
        raise ValueError(f"version.toml {version!r} is not x.y.z with each part under 1000")
    major, minor, patch = map(int, match.groups())
    return major * 1_000_000 + minor * 1_000 + patch


def check_version(plugin):
    uplugin, version = plugin / f"{plugin.name}.uplugin", plugin / "version.toml"
    missing = [p.name for p in (uplugin, version) if not p.is_file()]
    if missing:
        yield f"no {' or '.join(missing)}"
        return
    descriptor = json.loads(uplugin.read_text("utf-8-sig"))
    name = descriptor.get("VersionName")
    want = tomllib.loads(version.read_text("utf-8")).get("version")
    if name is None or name != want:
        yield f"VersionName {name!r} differs from version.toml {want!r}"
    try:
        number = version_number(want)
    except ValueError as error:
        yield str(error)
        return
    tied = descriptor.get("Version") == number
    if plugin.name in VERSION_HELD:
        if tied:
            yield "Version follows version.toml, so drop it from VERSION_HELD"
    elif not tied:
        yield f"Version {descriptor.get('Version')!r} should be {number} for version.toml {want!r}"


def check_support(plugin, mirrors):
    uplugin = plugin / f"{plugin.name}.uplugin"
    if plugin.name in THIRD_PARTY or not uplugin.is_file():
        return
    repo = mirrors.get(plugin.name)
    want = f"https://kbve.com/git/kbve/{repo}/" if repo else f"https://kbve.com/project/{plugin.name.lower()}/"
    url = json.loads(uplugin.read_text("utf-8-sig")).get("SupportURL")
    if url != want:
        yield f"SupportURL {url!r} should be {want}"


def check_urls(plugin):
    for path in own_files(plugin):
        for number, line in enumerate(path.read_bytes().split(b"\n"), 1):
            if OLD_URL.search(line):
                yield f"{path.relative_to(plugin).as_posix()}:{number}: gitlab.com/kbve URL, the repository is github.com/KBVE/kbve"


def check_cvars(plugin):
    if plugin.name not in NO_SHIPPING_CVARS:
        return
    for path in own_files(plugin):
        if path.suffix not in (".h", ".cpp"):
            continue
        guards = []
        for number, line in enumerate(path.read_text("utf-8-sig").split("\n"), 1):
            directive = DIRECTIVE.match(line)
            if not directive:
                if CVAR.search(line.split("//")[0]) and not any(guards):
                    yield f"{path.relative_to(plugin).as_posix()}:{number}: console variable outside !UE_BUILD_SHIPPING"
            elif directive[1] == "endif":
                guards.pop()
            elif directive[1].startswith("if"):
                guards.append(directive[1] == "if" and bool(NOT_SHIPPING.fullmatch(directive[2].strip())))
            else:
                guards[-1] = False


def published(path, root):
    """The kbve.com/git repo of each plugin directly under `root` that public.toml lists.

    `root` is from the repository root, which is what the paths in public.toml are.
    """
    entries = tomllib.loads(path.read_text("utf-8")).get("mirror", [])
    return {Path(e["path"]).name: e["repo"] for e in entries if Path(e["path"]).parent == root}


def check(unreal, mirrors, sul):
    rules = (partial(check_license, sul=sul), check_version, check_urls, check_cvars)
    for plugin in sorted(p for p in unreal.iterdir() if p.is_dir() and p.name != HOST):
        for rule in rules:
            for problem in rule(plugin):
                yield f"{plugin.name}: {problem}"
        for problem in check_support(plugin, mirrors):
            yield f"{plugin.name}: {problem}"


def main(argv=None, repo=ROOT):
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument(
        "--root",
        type=Path,
        help=f"the folder in the repository that holds the plugins, {UNREAL} when not given",
    )
    args = parser.parse_args(argv)
    repo = repo.resolve()
    try:
        root = (repo / (args.root or UNREAL)).resolve().relative_to(repo)
    except ValueError:
        parser.error(f"--root {args.root} is outside the repository")
    label = f"{root.as_posix()}/"
    if not (repo / root).is_dir():
        if args.root is not None:
            parser.error(f"{label} is not a folder")
        print(f"{label}: skipped, it is not in this checkout. --root names the folder that holds the plugins")
        return 0
    problems = list(check(repo / root, published(repo / MIRRORS, root), (repo / SUL).read_bytes()))
    print("\n".join(problems) or f"{label}: every plugin holds the baseline")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
