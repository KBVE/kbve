#!/usr/bin/env python3
"""Holds every locale to English's keys, slots and plural families.

A missing key is only counted, because it falls back to English.
"""

import json
import re
import sys
from pathlib import Path

BASE = "en"
SLOT = re.compile(r"\{\{\s*\w+\s*\}\}|\{\w+\}")
FORM = re.compile(r"_(?:zero|one|two|few|many|other)$")


def unique(pairs):
    found = {}
    for key, value in pairs:
        if key in found:
            raise ValueError(f"duplicate key {key!r}")
        found[key] = value
    return found


def load(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def flatten(node, prefix=""):
    for key, value in node.items():
        if isinstance(value, dict):
            yield from flatten(value, f"{prefix}{key}.")
        else:
            yield prefix + key, value


def slots(text):
    return {re.sub(r"\s", "", slot) for slot in SLOT.findall(text)}


def read_catalog(path, errors):
    where = f"{path.parent.name}/{path.name}"
    try:
        data = load(path)
    except ValueError as error:
        errors.append(f"{where}: {error}")
        return None
    if not isinstance(data, dict):
        errors.append(f"{where}: not an object")
        return None
    strings = {}
    for key, value in flatten(data):
        if isinstance(value, str) and value:
            strings[key] = value
        else:
            errors.append(f"{where}: {key} is not a non-empty string")
    return strings


def check_strings(where, strings, english, errors):
    for key, text in strings.items():
        plural = FORM.search(key)
        source = english.get(key)
        if source is None and plural:
            source = english.get(FORM.sub("_other", key))
        if source is None:
            errors.append(f"{where}: {key} is not in English")
            continue
        want, have = slots(source), slots(text)
        # A plural form may spell its number out: "one match".
        if plural:
            want, have = want - {"{{count}}"}, have - {"{{count}}"}
        if want != have:
            errors.append(f"{where}: {key} has slots {sorted(have)}, English has {sorted(want)}")


def check(root):
    """Returns (errors, coverage lines) for a locales directory."""
    errors, coverage = [], []
    try:
        listed = [row["code"] for row in load(root / "locales.json")]
    except (OSError, ValueError, KeyError, TypeError) as error:
        return [f"locales.json: {error!r}"], coverage
    present = sorted(path.name for path in root.iterdir() if path.is_dir())
    if len(set(listed)) != len(listed):
        errors.append("locales.json: a code is listed twice")
    errors += [f"locales.json: {code} has no directory" for code in listed if code not in present]
    errors += [f"{code}/ is not in locales.json" for code in present if code not in listed]

    english = {path.name: read_catalog(path, errors) for path in sorted((root / BASE).glob("*.json"))}
    if not english:
        errors.append(f"{BASE}/ has no catalogs")
    for name, strings in english.items():
        for key in strings or {}:
            if FORM.search(key) and FORM.sub("_other", key) not in strings:
                errors.append(f"{BASE}/{name}: {key} has no _other form")

    for code in present:
        if code == BASE:
            continue
        for path in sorted((root / code).glob("*.json")):
            where = f"{code}/{path.name}"
            strings = read_catalog(path, errors)
            if path.name not in english:
                errors.append(f"{where}: English has no such catalog")
                continue
            source = english[path.name]
            if strings is None or source is None:
                continue
            check_strings(where, strings, source, errors)
            missing = [key for key in source if key not in strings]
            if missing:
                coverage.append(f"{where}: {len(missing)} of {len(source)} keys fall back to English")
    return errors, coverage


def main():
    errors, coverage = check(Path(__file__).resolve().parent / "locales")
    for line in coverage:
        print(line)
    for line in errors:
        print(f"error: {line}", file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
