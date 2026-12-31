"""Lists, or with --apply removes, crate builds a newer build superseded.

Cargo names each build <crate>-<hash> and never deletes an old hash, so every
rebuild of an edited crate leaves its last copy in deps/. Age cannot pick the
dead ones: a fresh artifact is reused without being touched. The newest few
hashes per crate are kept instead, and one removed that was still wanted is
rebuilt.

    superseded.py [--apply] [--keep N] DEPS_DIR...
"""

import argparse
import collections
import os
import re

BUILD = re.compile(r"^(?:lib)?(.+)-([0-9a-f]{16})(?:\..+)?$")


def sweep(deps, keep, apply):
    crates = collections.defaultdict(lambda: collections.defaultdict(list))
    for entry in os.scandir(deps):
        build = BUILD.match(entry.name)
        if build and entry.is_file(follow_symlinks=False):
            st = entry.stat(follow_symlinks=False)
            crates[build[1]][build[2]].append((entry.path, st.st_mtime, st.st_blocks * 512))
    count = freed = 0
    for builds in crates.values():
        newest_first = sorted(builds.values(), key=lambda fs: max(f[1] for f in fs), reverse=True)
        for files in newest_first[keep:]:
            for path, _, blocks in files:
                count += 1
                freed += blocks
                if apply:
                    os.unlink(path)
    return count, freed


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--apply", action="store_true")
    parser.add_argument("--keep", type=int, default=3)
    parser.add_argument("deps", nargs="+")
    args = parser.parse_args()
    for deps in args.deps:
        count, freed = sweep(deps, args.keep, args.apply)
        if count:
            print(f"  drop {count} files ({freed / 2**30:.1f}G) in {deps}")


if __name__ == "__main__":
    main()
