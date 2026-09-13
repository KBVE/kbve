"""Convert a character pack's textures and repoint its glTF at the results.

A Quaternius character is a body glTF plus modular outfit pieces, and every one
of them references its textures by relative URI rather than embedding them --
``../../textures/T_Knight_BaseColor.png``. The pack ships those at 4K, which is
340MB nobody can send to a browser, so what lands in the repo is KTX2 at a
sensible size and the glTF has to be told where they went.

Both halves are here for the reason :mod:`kbve.unreal.textures` gives for its
own arrangement: when the converting half and the importing half were separate,
they drifted, and a set was being converted that the import side had never
heard of. One manifest drives both.

The manifest lives beside the assets it describes, so a set that is added
without a texture to go with it is visible in the same diff.

    kbve-bevy-characters <manifest.json> --source ~/Desktop/Quat

Idempotent: converting again overwrites, and a glTF already pointing at the
current format is left alone. A glTF pointing at a format this tool wrote
*previously* is moved on -- see ``PREVIOUS_EXTENSIONS``.
"""

from __future__ import annotations

import argparse
import json
import os
import struct
import sys
from pathlib import Path

from kbve.bevy.textures import EXTENSION, convert, tool

# Formats this tool has written before now, so models carrying one can be moved
# on. Append here rather than replacing: a tree may hold any of them.
PREVIOUS_EXTENSIONS = (".ktx2",)

# glTF chunk types, from the binary container spec.
CHUNK_JSON = 0x4E4F534A

# What each format is declared as in the glTF. bevy resolves an external URI by
# its path rather than this, so it is for every other tool that reads the file.
MIME_TYPES = {
    ".dds": "image/vnd-ms.dds",
    ".ktx2": "image/ktx2",
}


def read_gltf_json(path: Path) -> tuple[dict, list[tuple[int, bytes]]]:
    """The JSON chunk of a .glb, and every chunk verbatim for rewriting."""
    data = path.read_bytes()
    if data[:4] != b"glTF":
        raise ValueError(f"{path.name} is not a binary glTF")

    chunks: list[tuple[int, bytes]] = []
    offset = 12
    while offset < len(data):
        length, kind = struct.unpack_from("<II", data, offset)
        chunks.append((kind, data[offset + 8 : offset + 8 + length]))
        offset += 8 + length

    document = next(json.loads(blob) for kind, blob in chunks if kind == CHUNK_JSON)
    return document, chunks


def write_gltf_json(path: Path, document: dict, chunks: list[tuple[int, bytes]]) -> None:
    """Put a modified JSON chunk back, leaving every other chunk untouched.

    Chunks are padded to four bytes and the header's total length restated,
    both of which the spec requires and neither of which a reader will tell you
    about if they are wrong -- the file simply fails to parse.
    """
    encoded = json.dumps(document, separators=(",", ":")).encode()
    encoded += b" " * ((4 - len(encoded) % 4) % 4)

    out = bytearray(b"glTF" + struct.pack("<II", 2, 0))
    out += struct.pack("<II", len(encoded), CHUNK_JSON) + encoded
    for kind, blob in chunks:
        if kind == CHUNK_JSON:
            continue
        padded = blob + b"\x00" * ((4 - len(blob) % 4) % 4)
        out += struct.pack("<II", len(padded), kind) + padded

    struct.pack_into("<I", out, 8, len(out))
    path.write_bytes(bytes(out))


def repoint(models: Path, textures: Path, mapping: dict[str, str]) -> int:
    """Rewrite every glTF URI naming a converted texture. Returns files changed.

    The URI stays relative and is recomputed per model, because the pieces sit
    at two different depths -- `models/X.glb` and `models/outfits/X.glb` -- and
    one spelling cannot serve both. An absolute path would work only on the
    machine that ran this.
    """
    changed = 0
    for model in sorted(models.rglob("*.glb")):
        document, chunks = read_gltf_json(model)
        touched = False
        for image in document.get("images", []):
            uri = image.get("uri")
            if not uri:
                continue
            replacement = mapping.get(Path(uri).name)
            if not replacement:
                continue
            image["uri"] = os.path.relpath(textures / replacement, model.parent)
            image["mimeType"] = MIME_TYPES[Path(replacement).suffix]
            touched = True
        if touched:
            write_gltf_json(model, document, chunks)
            changed += 1
            print(f"  repointed {model.relative_to(models)}")
    return changed


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="kbve-bevy-characters",
        description="Convert a character pack's textures and repoint its glTF at them.",
    )
    ap.add_argument("manifest", type=Path)
    ap.add_argument("--source", type=Path, required=True, help="root the manifest's source paths are under")
    ap.add_argument("--convert-only", action="store_true")
    ap.add_argument("--repoint-only", action="store_true")
    args = ap.parse_args(argv)

    if not args.manifest.is_file():
        print(f"error: no manifest at {args.manifest}", file=sys.stderr)
        return 1

    spec = json.loads(args.manifest.read_text())
    root = args.manifest.parent
    textures = (root / spec["textures"]).resolve()
    models = (root / spec["models"]).resolve()

    mapping: dict[str, str] = {}

    if not args.repoint_only:
        if not (tool("magick") and tool("basisu")):
            return 1
        for entry in spec["sets"]:
            source = (args.source / entry["source"]).expanduser()
            if not source.is_dir():
                print(f"error: missing source for {entry['stem']}: {source}", file=sys.stderr)
                return 1
            print(f"[characters] {entry['stem']} at {entry['size']}px")
            written = convert(
                source,
                textures,
                entry["stem"],
                entry["size"],
                False,
                entry["kinds"],
                entry.get("variant", 1),
                entry["stem"],
            )
            if written <= 0:
                print(f"error: nothing converted for {entry['stem']}", file=sys.stderr)
                return 1

    # Built from the manifest rather than from what is on disk, so a texture
    # left over from an earlier run cannot quietly become the thing a model
    # points at.
    #
    # Both the pack's original name and whatever this tool wrote last time, so
    # a format change can be applied to models that were already repointed. A
    # mapping keyed only on the original `.png` matches nothing on a second
    # pass, reports every model unchanged, and leaves the glTF pointing at
    # files that are no longer there.
    for entry in spec["sets"]:
        for old, kind in entry["replaces"].items():
            target = f"{entry['stem']}_{kind}{EXTENSION}"
            mapping[old] = target
            for previous in PREVIOUS_EXTENSIONS:
                mapping[f"{entry['stem']}_{kind}{previous}"] = target

    if not args.convert_only:
        print("[characters] repointing models")
        print(f"[characters] {repoint(models, textures, mapping)} model(s) changed")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
