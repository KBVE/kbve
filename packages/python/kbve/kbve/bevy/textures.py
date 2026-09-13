"""Convert PBR source sets to the block-compressed textures a bevy game loads.

A PNG is decoded to raw RGBA8 before it reaches the GPU, so a 1024-square map
costs 4MB of video memory whatever it cost on disk. A BC7 texture is uploaded
as blocks and *stays* compressed there, at one byte per texel -- a quarter of
the PNG -- and the download is smaller too, though video memory is the reason.

**BC7 in a DDS, not Basis in a KTX2, and the reason is the browser.** Basis is
the better idea: one file transcoded at load into whatever block format the
adapter turns out to offer, which is exactly the problem WebGPU poses. It is
also unbuildable for wasm. bevy's `basis-universal` feature pulls
basis-universal-sys, whose build script compiles all seventeen files of the
Basis *encoder* -- no feature gate, no target gate -- alongside the transcoder
bevy actually uses. The encoder is ordinary hosted C++, it includes <stdlib.h>,
and wasm32-unknown-unknown has no libc:

    basisu.h:53:10: fatal error: 'stdlib.h' file not found

So the web build could not compile, and gating Basis to native left the browser
loading nothing and drawing characters untextured. BC7 needs no C++ at all:
bevy's `dds` feature is pure Rust and maps the format straight through.

The cost of giving up runtime transcoding is smaller than it looks. Measured on
a 1024-square base colour: UASTC in a KTX2 is 1.2MB, BC7 in a DDS is 1.33MB --
about 11% -- and zstd recovers only ~17% of that, which Cloudflare's gzip
already gets on the wire. The real cost is coverage: BC is desktop, so a mobile
browser needs an ASTC build beside this one. That is a second output of the
same pipeline, not a different pipeline.

Requires `basisu` and `magick` on PATH. Both are native binaries, so neither
can be a dependency of this package; the committed DDS is the artifact and a
fresh clone needs neither, the same arrangement :mod:`kbve.unreal.textures`
has with ImageMagick.

    python -m kbve.bevy.textures <source-dir> --out <dir> --size 1024
"""

from __future__ import annotations

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

# What each map is looked for as, and how it must be encoded.
#
# `srgb` decides whether the values are a colour that should be read through
# the transfer function or a measurement that must not be; getting it wrong on
# a normal map bends every lighting calculation that samples it.
#
# Every map is BC7. It is the only block format that holds a normal without
# visible banding, and splitting by kind would buy a little size for a second
# format to get wrong.
#
# Several naming conventions rather than one: Quaternius writes `T_<set>_ORM`,
# PolyHaven writes `<set>_nor_gl_1k`, and a pack that names its maps some third
# way is the usual case rather than the exception.
KINDS = {
    "basecolor": {
        "names": ("BaseColor", "basecolor", "Albedo", "albedo", "color", "diff"),
        "srgb": True,
    },
    "normal": {
        # OpenGL convention first: bevy samples green-up, and a pack shipping
        # both conventions names them apart rather than leaving it to be
        # guessed.
        "names": ("Normal_gl", "normal_gl", "nor_gl", "Normal", "normal"),
        "srgb": False,
    },
    "orm": {
        "names": ("ORM", "orm", "OcclusionRoughnessMetallic"),
        "srgb": False,
    },
    "roughness": {
        "names": ("Roughness", "roughness", "rough"),
        "srgb": False,
    },
}

EXTENSIONS = ("png", "jpg", "jpeg", "tga", "exr")

# What a converted map is written as. Quoted once: the importer builds the same
# name to point a glTF at it, and the two drifting apart is a texture that
# converts cleanly and is never loaded.
EXTENSION = ".dds"


def tool(name: str) -> bool:
    """Whether a native binary this module shells out to is installed."""
    if shutil.which(name):
        return True
    print(f"error: {name} not on PATH", file=sys.stderr)
    return False


def find_map(source: Path, kind: str, variant: int = 1, stem: str | None = None) -> Path | None:
    """The file in `source` holding `kind`, or None.

    `stem` scopes the search to one set. A directory holding several -- the
    character textures keep `T_Knight_*`, `T_Hair_1_*` and `T_Regular_Male_*`
    side by side -- otherwise answers with whichever set happens to own the
    shortest name for each map, and returns a base colour, a normal and a
    roughness belonging to three different things.

    Matched on the suffix rather than the whole name so a set can be found
    without being told what it calls itself, which is what lets a directory be
    pointed at rather than enumerated.

    `variant` picks between colourways, which a pack names by inserting a digit
    into an otherwise identical name: `T_Knight_BaseColor` is the first,
    `T_Knight_2_BaseColor` the second. Sorting those lexicographically puts the
    second one first, because `2` precedes `B` -- so the primary is chosen by
    length instead, the numbered names being strictly longer.
    """
    for name in KINDS[kind]["names"]:
        for extension in EXTENSIONS:
            hits = sorted(source.glob(f"*{name}*.{extension}"), key=lambda p: (len(p.name), p.name))
            if stem:
                hits = [h for h in hits if h.name.lower().startswith(stem.lower())]
            if hits:
                return hits[variant - 1] if variant <= len(hits) else None
    return None


def encode(source: Path, out: Path, kind: str, size: int, flip: bool) -> bool:
    """Downscale one map and encode it to a BC7 DDS."""
    spec = KINDS[kind]
    scaled = out.with_suffix(".scaled.png")

    # Resized before encoding rather than by basisu, so the filter is the same
    # one the rest of the repo's texture conversion uses and a bad resize is
    # visible as a PNG rather than only after transcoding.
    resize = ["magick", str(source), "-resize", f"{size}x{size}!", "-depth", "8", str(scaled)]
    if subprocess.run(resize, capture_output=True, text=True).returncode != 0:
        print(f"error: magick failed on {source.name}", file=sys.stderr)
        return False

    argv = [
        "basisu",
        "-dds",
        "-dds_format",
        "BC7",
        "-mipmap",
        "-file",
        str(scaled),
        "-output_file",
        str(out),
    ]
    # Chooses between the sRGB and UNORM variants of the same block format,
    # which is what tells the sampler whether to undo a transfer function that
    # was never applied.
    argv.append("-srgb" if spec["srgb"] else "-linear")
    if flip:
        argv.append("-y_flip")

    proc = subprocess.run(argv, capture_output=True, text=True)
    scaled.unlink(missing_ok=True)
    if proc.returncode != 0:
        print(f"error: basisu failed on {source.name}: {(proc.stdout or '').strip()[-300:]}", file=sys.stderr)
        return False
    return True


def convert(
    source: Path,
    out: Path,
    prefix: str,
    size: int,
    flip: bool,
    kinds: list[str],
    variant: int,
    stem: str | None,
) -> int:
    """Convert every requested map found in `source`."""
    out.mkdir(parents=True, exist_ok=True)
    written = 0

    for kind in kinds:
        # Only base colour has colourways; a pack ships one normal and one ORM
        # that every recolour shares, so asking for the third of those is
        # asking for a file that does not exist.
        found = find_map(source, kind, variant if kind == "basecolor" else 1, stem)
        if not found:
            print(f"  {kind:<10} -- not found, skipped")
            continue
        target = out / f"{prefix}_{kind}{EXTENSION}"
        if not encode(found, target, kind, size, flip):
            return -1
        codec = "BC7 sRGB" if KINDS[kind]["srgb"] else "BC7"

        before = found.stat().st_size
        after = target.stat().st_size
        print(f"  {kind:<10} {found.name} -> {target.name}  {codec:<8} {before / 1e6:6.1f}MB -> {after / 1e6:5.2f}MB")
        written += 1

    return written


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="kbve-bevy-textures",
        description="Convert a PBR source set to BC7 for a bevy game.",
    )
    ap.add_argument("source", type=Path, help="directory holding the source maps")
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--prefix", required=True, help="name the outputs are written under")
    ap.add_argument("--size", type=int, default=1024)
    ap.add_argument(
        "--kinds",
        nargs="+",
        default=["basecolor", "normal", "orm"],
        choices=sorted(KINDS),
    )
    # Off by default: glTF puts the UV origin at the top left, which is where a
    # PNG's first row already is. Turn it on only if a texture arrives upside
    # down, which means the source was authored the other way up.
    ap.add_argument("--flip", action="store_true", help="flip vertically while encoding")
    ap.add_argument(
        "--stem",
        default=None,
        help="only consider files whose name starts with this, for a directory holding several sets",
    )
    ap.add_argument(
        "--variant",
        type=int,
        default=1,
        help="which base-colour colourway to take, 1 being the pack's primary",
    )
    args = ap.parse_args(argv)

    if not args.source.is_dir():
        print(f"error: no such directory: {args.source}", file=sys.stderr)
        return 1
    if not (tool("magick") and tool("basisu")):
        return 1

    print(f"[bevy-textures] {args.source} -> {args.out} at {args.size}px")
    written = convert(
        args.source,
        args.out,
        args.prefix,
        args.size,
        args.flip,
        args.kinds,
        args.variant,
        args.stem,
    )
    if written < 0:
        return 1
    if written == 0:
        print("error: no maps matched; is this the right directory?", file=sys.stderr)
        return 1
    print(f"[bevy-textures] wrote {written} texture(s)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
