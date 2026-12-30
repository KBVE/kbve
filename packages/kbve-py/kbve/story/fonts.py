"""The faces the game letters in beyond its own: Fira Mono whole, for the
menus, in place of Bevy's own, which is ASCII alone; Rajdhani whole, for
titles and buttons; and where Comic Neue or
Fira has no letter, Noto, bold to sit beside them, Japanese cut to the kana and
to the kanji the game says, since the whole of it is ten megabytes.

    kbve-fonts --out <game fonts dir> --said <json>... [--cache <dir>]

Every string in the --said files (catalogs, a language list) is a letter the
game says. Run again once a translation brings kanji the game has not said
before; a game's tests should name any letter no face it ships has.
"""
import argparse
import hashlib
import json
import os
import shutil
import urllib.request

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

NOTO = "https://github.com/google/fonts/raw/main/ofl/"
SOURCES = {
    "NotoSansDevanagari[wdth,wght].ttf": (
        "notosansdevanagari/NotoSansDevanagari%5Bwdth,wght%5D.ttf",
        "14ec4af41f27482216d1c2229f417ff9b1425e1babb014e57d1d40d03229853e",
    ),
    "NotoSansJP[wght].ttf": (
        "notosansjp/NotoSansJP%5Bwght%5D.ttf",
        "c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f",
    ),
    "Devanagari-OFL.txt": (
        "notosansdevanagari/OFL.txt",
        "a216f6f8d85c7228093e0ee5e258d9d377e6671f68acb4db1930b29583d0f331",
    ),
    "OFL.txt": (
        "notosansjp/OFL.txt",
        "1c05c68c34f9708415aada51f17e1b0092d2cea709bf4a94cd38114f9e73d7d9",
    ),
    "FiraMono-Medium.ttf": (
        "firamono/FiraMono-Medium.ttf",
        "a5bc1a2db2f65946049de615ecc08603d788eb0c02b520f4ed95f05a5cc58532",
    ),
    "Fira-OFL.txt": (
        "firamono/OFL.txt",
        "d1829ff3455bbf3b9d13dfb0a57758a863107c9108aab48558f26f37f1094180",
    ),
    "Rajdhani-SemiBold.ttf": (
        "rajdhani/Rajdhani-SemiBold.ttf",
        "94bbd25a18ca665999feb05a537de9fd2b860dcfb78bbe9ca00270825bf235da",
    ),
    "Rajdhani-OFL.txt": (
        "rajdhani/OFL.txt",
        "f62ef357d3a1c3d27edd35a6e1ba350e8a8d13499797964eeadefbf0b3b15d1f",
    ),
}
# Comic Neue Bold's weight.
BOLD = 700
# Every letter of a script that is small enough to keep whole, with the
# joiners that pick a conjunct's form and the circle a broken one hangs on; and
# Japanese's kana, marks, full-width forms and the spaces and joiners of
# General Punctuation, which any line may use.
WHOLE = {
    "NotoSansDevanagari-Bold.ttf": [
        (0x0900, 0x097F), (0xA8E0, 0xA8FF), (0x1CD0, 0x1CFF), (0x200C, 0x200D), (0x25CC, 0x25CC),
    ],
    "NotoSansJP-Bold.ttf": [(0x2000, 0x206F), (0x3000, 0x30FF), (0x31F0, 0x31FF), (0xFF00, 0xFFEF)],
}


def fetched(name, cache):
    path = os.path.join(cache, name)
    url, sha = SOURCES[name]
    if not os.path.isfile(path) or hashlib.sha256(open(path, "rb").read()).hexdigest() != sha:
        os.makedirs(cache, exist_ok=True)
        with urllib.request.urlopen(NOTO + url) as got, open(path + ".part", "wb") as f:
            f.write(got.read())
        if hashlib.sha256(open(path + ".part", "rb").read()).hexdigest() != sha:
            raise SystemExit(f"fonts: {name} is not the file it was")
        os.replace(path + ".part", path)
    return path


def said(paths):
    """Every letter the strings of these JSON files say."""
    letters = set()

    def walk(x):
        if isinstance(x, (dict, list)):
            for v in x.values() if isinstance(x, dict) else x:
                walk(v)
        elif isinstance(x, str):
            letters.update(x)

    for path in paths:
        with open(path) as f:
            walk(json.load(f))
    return letters


def made(source, name, letters, out, cache):
    # The time it is made at is no part of it, or every run is a change.
    face = TTFont(fetched(source, cache), recalcTimestamp=False)
    axes = {a.axisTag: a for a in face["fvar"].axes}
    # Named as the weight it is, or a face looked up by family and style is not found.
    at = {"wght": BOLD, **({"wdth": 100} if "wdth" in axes else {})}
    face = instancer.instantiateVariableFont(face, at, updateFontNames=True)
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    cut = subset.Subsetter(options)
    unicodes = {c for lo, hi in WHOLE[name] for c in range(lo, hi + 1)} | {ord(c) for c in letters}
    cut.populate(unicodes=unicodes)
    cut.subset(face)
    face["head"].modified = face["head"].created
    face.save(os.path.join(out, name))
    return len(face.getBestCmap()), os.path.getsize(os.path.join(out, name))


# Each face made, from what, and the licence beside it.
MADE = (
    ("NotoSansDevanagari[wdth,wght].ttf", "NotoSansDevanagari-Bold.ttf", "Devanagari-OFL.txt"),
    ("NotoSansJP[wght].ttf", "NotoSansJP-Bold.ttf", "OFL.txt"),
)
# Kept whole, with the licence beside it.
WHOLLY = (
    ("FiraMono-Medium.ttf", "FiraMono-Medium.ttf", "Fira-OFL.txt"),
    ("Rajdhani-SemiBold.ttf", "Rajdhani-SemiBold.ttf", "Rajdhani-OFL.txt"),
)


def main():
    ap = argparse.ArgumentParser(prog="kbve-fonts", description=__doc__,
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True, help="the game's fonts folder")
    ap.add_argument("--said", nargs="+", required=True, help="JSON files whose strings the game says")
    ap.add_argument("--cache", default=os.path.join("target", "fonts"),
                    help="where the sources are kept (default %(default)s)")
    args = ap.parse_args()
    letters = said(args.said)
    for source, name, licence in MADE:
        mine = {c for c in letters if ord(c) > 0x2E7F} if "JP" in name else set()
        count, size = made(source, name, mine, args.out, args.cache)
        shutil.copy(fetched(licence, args.cache), os.path.join(args.out, name.split("-")[0] + "-OFL.txt"))
        print(f"fonts: {name}, {count} letters, {size / 1e3:.0f} KB")
    for source, name, licence in WHOLLY:
        shutil.copy(fetched(source, args.cache), os.path.join(args.out, name))
        shutil.copy(fetched(licence, args.cache), os.path.join(args.out, name.split("-")[0] + "-OFL.txt"))
