#!/usr/bin/env python3
"""Catch schema-mirror objects that no migration creates.

packages/data/sql/schema is a hand-written mirror of what the database is
meant to hold; packages/data/sql/dbmate/migrations is what actually builds
it. Nothing kept them honest, so the mirror accumulated functions that live
in production -- put there by hand, or by a migration since rewritten -- and
in no migration at all. A database rebuilt from migrations simply lacks
them, which is how profile.get_id_by_username came to be called by
20260913070000's proxy_ functions: present in prod and in the mirror,
absent from every migration, so it worked against prod and threw against a
fresh build.

Objects already drifted are recorded in the baseline. The guard fails on new
drift only; `--write` re-records after a drift is genuinely resolved.
"""

import argparse
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
MIRROR = ROOT / "packages/data/sql/schema"
MIGRATIONS = ROOT / "packages/data/sql/dbmate/migrations"
BASELINE = pathlib.Path(__file__).with_name("sql-mirror-drift-baseline.txt")

# Overloads are collapsed to schema.name: the question here is whether a
# migration creates the object at all, and tracking argument lists would make
# the guard brittle against a signature change that is not drift.
FUNCTION = re.compile(
    r"\bCREATE\s+(?:OR\s+REPLACE\s+)?FUNCTION\s+([a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*)\s*\(",
    re.IGNORECASE,
)
TABLE = re.compile(
    r"\bCREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*)",
    re.IGNORECASE,
)
DROP_FUNCTION = re.compile(
    r"\bDROP\s+FUNCTION\s+(?:IF\s+EXISTS\s+)?([a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*)",
    re.IGNORECASE,
)
DROP_TABLE = re.compile(
    r"\bDROP\s+TABLE\s+(?:IF\s+EXISTS\s+)?([a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*)",
    re.IGNORECASE,
)


def up_section(text: str) -> str:
    """Only the up half builds the database; the down half tears it down."""
    lowered = text.lower()
    start = lowered.find("-- migrate:up")
    if start == -1:
        return text
    end = lowered.find("-- migrate:down", start)
    return text[start:] if end == -1 else text[start:end]


def declared(text: str) -> set[str]:
    return {m.lower() for m in FUNCTION.findall(text)} | {
        m.lower() for m in TABLE.findall(text)
    }


def built_by_migrations() -> set[str]:
    objects: set[str] = set()
    for path in sorted(MIGRATIONS.glob("*.sql")):
        up = up_section(path.read_text(encoding="utf-8"))
        # Order within a file matters: "DROP FUNCTION IF EXISTS x" immediately
        # followed by "CREATE OR REPLACE FUNCTION x" is how a signature change
        # is written, and applying every drop after every create would read
        # that as a retirement and flag a function the migration does create.
        events: list[tuple[int, bool, str]] = []
        for pattern, creates in (
            (FUNCTION, True),
            (TABLE, True),
            (DROP_FUNCTION, False),
            (DROP_TABLE, False),
        ):
            for match in pattern.finditer(up):
                events.append((match.start(), creates, match.group(1).lower()))
        for _, creates, name in sorted(events, key=lambda e: e[0]):
            if creates:
                objects.add(name)
            else:
                objects.discard(name)
    return objects


def declared_in_mirror() -> set[str]:
    objects: set[str] = set()
    for path in sorted(MIRROR.rglob("*.sql")):
        objects |= declared(path.read_text(encoding="utf-8"))
    return objects


def read_baseline() -> set[str]:
    if not BASELINE.exists():
        return set()
    return {
        line.strip()
        for line in BASELINE.read_text(encoding="utf-8").splitlines()
        if line.strip() and not line.startswith("#")
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--write",
        action="store_true",
        help="re-record the baseline after drift is genuinely resolved",
    )
    args = parser.parse_args()

    if not MIRROR.is_dir() or not MIGRATIONS.is_dir():
        print("sql-mirror-drift: expected paths are missing", file=sys.stderr)
        return 1

    drift = declared_in_mirror() - built_by_migrations()
    baseline = read_baseline()

    if args.write:
        body = "\n".join(sorted(drift))
        BASELINE.write_text(
            "# Objects the schema mirror declares that no migration creates.\n"
            "# A database rebuilt from migrations alone will not have these.\n"
            "# Regenerate with: moon run guards:sync-sql-mirror\n"
            f"{body}\n",
            encoding="utf-8",
        )
        print(f"sql-mirror-drift: recorded {len(drift)} known drifted object(s)")
        return 0

    new = sorted(drift - baseline)
    fixed = sorted(baseline - drift)

    if new:
        print("sql-mirror-drift: declared in the schema mirror, created by no migration:")
        for name in new:
            print(f"  {name}")
        print()
        print("A database rebuilt from migrations will not have these, so anything")
        print("calling them works against production and fails against a fresh build.")
        print("Add a migration that creates them, or drop them from the mirror.")
        return 1

    if fixed:
        print("sql-mirror-drift: these are no longer drifted:")
        for name in fixed:
            print(f"  {name}")
        print()
        print("Run `moon run guards:sync-sql-mirror` to re-record the baseline.")
        return 1

    print(f"sql-mirror-drift: ok ({len(baseline)} known, no new drift)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
