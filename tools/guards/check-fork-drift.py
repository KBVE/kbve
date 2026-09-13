#!/usr/bin/env python3
"""Fail when a file forked from another project stops matching its source.

`services/mail` is a fork of `apps/herbmail/api` that will replace it once it
is fully fleshed out. Until then both are live and every change to the original
has to be copied across by hand. That is not a process anyone follows: the fork
went two features behind within weeks (#17240), and one day after being brought
level it was behind again (#17236 -> #17294).

The drift is invisible in review. Each pull request touches one of the two and
reads correctly on its own; nothing in the diff says a second copy exists. It
surfaces later as a feature that works on one domain and not the other.

Not every file in the fork is meant to match -- `https.rs` drops the Astro
hosting and runs a real CORS allowlist, `hooks.rs` bounces with the domain the
message was addressed to rather than a hard-coded one. Those are decisions, so
they are simply not listed here. A pair listed below is a pair that is supposed
to be byte-for-byte identical, which makes `diff` the whole check.

The real fix is a shared crate. This guard is what keeps the copies honest in
the meantime, and it is how the cutover proves it dropped nothing.
"""

from __future__ import annotations

import difflib
import sys
from pathlib import Path

# (fork, source) pairs that must stay byte-for-byte identical.
PAIRS: list[tuple[str, str]] = [
    (
        "services/mail/src/transport/mail.rs",
        "apps/herbmail/api/src/transport/mail.rs",
    ),
]


def main() -> int:
    drifted: list[tuple[str, str, list[str]]] = []
    missing: list[str] = []

    for fork, source in PAIRS:
        fork_path, source_path = Path(fork), Path(source)
        for path in (fork_path, source_path):
            if not path.is_file():
                missing.append(str(path))
        if missing:
            continue

        fork_text = fork_path.read_text()
        source_text = source_path.read_text()
        if fork_text == source_text:
            continue

        diff = list(
            difflib.unified_diff(
                source_text.splitlines(keepends=True),
                fork_text.splitlines(keepends=True),
                fromfile=source,
                tofile=fork,
                n=1,
            )
        )
        drifted.append((fork, source, diff))

    if missing:
        print(
            "A declared fork pair names a file that does not exist:\n"
            + "\n".join(f"  {p}" for p in missing)
            + "\nIf the file moved, update PAIRS in tools/guards/check-fork-drift.py.",
            file=sys.stderr,
        )
        return 1

    if drifted:
        many = len(drifted) > 1
        print(
            f"{len(drifted)} forked file{'s' if many else ''} "
            f"no longer {'match' if many else 'matches'} the source "
            f"{'they are' if many else 'it is'} copied from.\n"
            "Whichever side changed, the other has to carry the same change, or "
            "the two services answer the same request differently.\n",
            file=sys.stderr,
        )
        for fork, source, diff in drifted:
            print(f"  {fork}\n      forked from {source}", file=sys.stderr)
            print(f"      copy it across:  cp {source} {fork}\n", file=sys.stderr)
            for line in diff:
                print(f"      {line.rstrip()}", file=sys.stderr)
            print(file=sys.stderr)
        return 1

    print(f"{len(PAIRS)} forked file(s) match their source.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
