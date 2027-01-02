"""Bake the leaf sprays used by OPSZ's three-dimensional trees.

The placement and lanceolate leaf profile follow the Rareicon tree formula as
ported to ChuckRPG's forest. Geometry is grown in Godot, not baked into cards.
"""

from math import cos, pi, sin, sqrt
from pathlib import Path
from random import Random

from PIL import Image, ImageDraw


SIDE = 160
PICKS = 4
SUMMER = ((214, 226, 138), (168, 198, 100), (106, 138, 64),
          (72, 106, 70), (40, 72, 73), (18, 37, 45))
OUT = Path(__file__).resolve().parents[1] / "game" / "art" / "leaf_sprays.png"
BARK_SOURCE = Path(__file__).resolve().parents[3] / "apps" / "chuckrpg" / "game" / "public" / "textures" / "bark.png"


def leaf(draw: ImageDraw.ImageDraw, x: float, y: float, angle: float, length: float,
         width: float, shade: float) -> None:
    right = (cos(angle), sin(angle))
    across = (-right[1], right[0])
    outline = []
    for side in (-1, 1):
        steps = range(17) if side == -1 else range(16, -1, -1)
        for step in steps:
            along = step / 16
            half = width * sin(pi * along ** 0.7) ** 0.85
            distance = (along - 0.5) * length
            outline.append((x + right[0] * distance + across[0] * half * side,
                            y + right[1] * distance + across[1] * half * side))
    # Each leaf has its own value; the thin central vein stays visible up close.
    step = 0.7 + (1 - (0.28 + shade * 0.72)) * 3.9
    low = min(4, int(step))
    color = tuple(int(SUMMER[low][channel] * (1 - (step - low))
                      + SUMMER[low + 1][channel] * (step - low))
                  for channel in range(3))
    draw.polygon(outline, fill=(*color, 255))
    a = (x - right[0] * length * 0.37, y - right[1] * length * 0.37)
    b = (x + right[0] * length * 0.4, y + right[1] * length * 0.4)
    draw.line((a, b), fill=(min(255, color[0] + 20), min(255, color[1] + 24),
                            min(255, color[2] + 14), 255), width=1)


def main() -> None:
    atlas = Image.new("RGBA", (SIDE * PICKS, SIDE))
    for pick in range(PICKS):
        random = Random(417 + pick)
        picture = Image.new("RGBA", (SIDE, SIDE))
        draw = ImageDraw.Draw(picture)
        lobes = (random.random() * 6, random.random() * 6)
        for n in range(120):
            out = sqrt(1 - n / 120)
            turn = n * 2.399963 + random.random() * 0.7
            rim = SIDE * 0.38 * (1 + 0.2 * sin(turn * 3 + lobes[0])
                                 + 0.13 * sin(turn * 5 + lobes[1]))
            x = SIDE / 2 + cos(turn) * out * rim
            y = SIDE / 2 + sin(turn) * out * rim
            angle = turn + (random.random() - 0.5) * 2.2
            length = 11 + random.random() * 6
            leaf(draw, x, y, angle, length, length * (0.3 + random.random() * 0.12),
                 random.random() * 0.58 + (1 - out) * 0.1)
        atlas.alpha_composite(picture, (pick * SIDE, 0))
    atlas.save(OUT)
    # ChuckRPG bakes these from Poly Haven's CC0 maps. The upper row is color;
    # the lower row is height, whose wrapped slope becomes the bark normal.
    with Image.open(BARK_SOURCE) as bark:
        for kind, name in enumerate(("bark", "bark_willow")):
            x = kind * 256
            bark.crop((x, 0, x + 256, 256)).save(OUT.with_name(f"{name}.png"))
            high = bark.crop((x, 256, x + 256, 512)).convert("L")
            values = high.load()
            normal = Image.new("RGB", (256, 256))
            pixels = normal.load()
            steep = 0.035 * 256 / 1.2 / 2
            for y in range(256):
                for px in range(256):
                    dx = (values[(px - 1) % 256, y] - values[(px + 1) % 256, y]) / 255 * steep
                    dy = (values[px, (y - 1) % 256] - values[px, (y + 1) % 256]) / 255 * steep
                    length = sqrt(dx * dx + dy * dy + 1)
                    pixels[px, y] = (int(127.5 + dx / length * 127.5),
                                     int(127.5 + dy / length * 127.5),
                                     int(127.5 + 1 / length * 127.5))
            normal.save(OUT.with_name(f"{name}_normal.png"))


if __name__ == "__main__":
    main()
