"""Cuts the game's fonts to what it needs, as one small file for each kind of writing.

uv run --with fonttools --with brotli bake/fonts.py FUSION_12.woff2 FUSION_10.woff2 SevenFifteenMonoRounded-Regular.ttf \
    ../../rentearth/game/assets/fonts/NotoSansDevanagari-Bold.ttf

Fusion Pixel: https://github.com/TakWolf/fusion-pixel-font, the proportional Japanese builds. Its licence keeps
its name for whole copies of it, so what is cut from it has another.
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

OUT = Path(__file__).parent.parent / "src" / "fonts"


def span(*parts):
    return {c for a, b in parts for c in range(a, b + 1)}


def jis():
    """What a Japanese text may be written in: JIS X 0208."""
    out = set()
    for a in range(0xA1, 0xF5):
        for b in range(0xA1, 0xFF):
            try:
                out.add(ord(bytes((a, b)).decode("euc_jp")))
            except (UnicodeDecodeError, TypeError):
                pass
    return {c for c in out if c >= 0x2E80}


LATIN = span((0x20, 0x7E), (0xA0, 0x17F), (0x2010, 0x2027), (0x2030, 0x203A), (0x2190, 0x2193), (0xD7, 0xD7))
JAPANESE = jis() | span((0x3000, 0x30FF), (0xFF00, 0xFFEF))
CYRILLIC = span((0x370, 0x52F))
HINDI = span((0x20, 0x7E), (0x900, 0x97F), (0xA8E0, 0xA8FF), (0x200C, 0x200D), (0x2010, 0x2027), (0xB7, 0xB7), (0xD7, 0xD7), (0x25CC, 0x25CC))


def cut(source, to, keep, name):
    font = TTFont(source)
    options = subset.Options(flavor="woff2", layout_features=["*"], name_IDs=[0, 1, 2, 3, 4, 5, 6, 13, 14], hinting=False)
    s = subset.Subsetter(options)
    s.populate(unicodes=keep & set(font.getBestCmap()))
    s.subset(font)
    for record in font["name"].names:
        if name and record.nameID in (1, 3, 4, 6, 16):
            record.string = name.replace(" ", "") if record.nameID == 6 else name
    if name and "CFF " in font:
        cff = font["CFF "].cff
        cff.fontNames = [name.replace(" ", "")]
        for key in ("FullName", "FamilyName"):
            if hasattr(cff.topDictIndex[0], key):
                setattr(cff.topDictIndex[0], key, name)
    font.flavor = "woff2"
    font.save(OUT / to)
    print(to, len(font.getBestCmap()), (OUT / to).stat().st_size)


twelve, ten, seven, noto = sys.argv[1:]
OUT.mkdir(exist_ok=True)
for size, source in ((12, twelve), (10, ten)):
    for of, keep in (("latin", LATIN), ("japanese", JAPANESE), ("cyrillic", CYRILLIC)):
        cut(source, f"small-{size}-{of}.woff2", keep, f"Chuck Small {size}")
cut(seven, "hindi.woff2", HINDI, None)
cut(noto, "small-hindi.woff2", HINDI - LATIN | {0x20}, None)
