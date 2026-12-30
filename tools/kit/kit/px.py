"""What the renders look like through the packed atlas's palette: building
renders pixelled at 3x with the stand-ins left magenta, and a contact sheet of
every packed piece at 2x with its foot ticked. PIL only, no Blender."""

import os

from PIL import Image, ImageDraw

BG = (58, 74, 44, 255)


def palette_of(atlas):
    colours = sorted({c[:3] for _, c in atlas.getcolors(1 << 20) if c[3]})
    pal = Image.new("P", (1, 1))
    flat = [v for c in colours for v in c]
    pal.putpalette(flat + flat[:3] * (256 - len(colours)))
    return pal


def views(atlas, renders):
    """Every `<renders>/*.png` beside itself as `*_px.png`."""
    pal = palette_of(atlas)
    for name in sorted(os.listdir(renders)):
        if not name.endswith(".png") or name.endswith("_px.png"):
            continue
        im = Image.open(os.path.join(renders, name)).convert("RGBA")
        solid = im.getchannel("A").point(lambda a: 255 if a >= 128 else 0)
        q = im.convert("RGB").quantize(palette=pal, dither=Image.Dither.NONE).convert("RGBA")
        q.putalpha(solid)
        hsv = im.convert("RGB").convert("HSV")
        magenta = hsv.getchannel("H").point(lambda h: 255 if 205 <= h <= 235 else 0)
        sat = hsv.getchannel("S").point(lambda v: 255 if v > 90 else 0)
        keep = Image.composite(magenta, Image.new("L", im.size, 0), sat)
        q.paste(im, (0, 0), Image.composite(keep, Image.new("L", im.size, 0), solid))
        out = Image.new("RGBA", q.size, BG)
        out.alpha_composite(q)
        k = 3
        out.resize((q.width * k, q.height * k), Image.NEAREST).convert("RGB").save(os.path.join(renders, name[:-4] + "_px.png"))


def contact(atlas, kit, path, sheet_w=2400):
    cells = []
    for n in kit:
        x, y, w, h = kit[n]["rect"]
        crop = atlas.crop((x, y, x + w, y + h)).resize((w * 2, h * 2), Image.NEAREST)
        fx, fy = kit[n]["foot"]
        cells.append((n, crop, (fx * 2, fy * 2)))
    cells.sort(key=lambda c: (-c[1].height, c[0]))
    placed, x, y, shelf = [], 0, 0, 0
    for n, c, foot in cells:
        cw = max(c.width, 7 * len(n) + (32 if kit[n]["flat"] else 0)) + 12
        ch = c.height + 22
        if x + cw > sheet_w:
            x, y, shelf = 0, y + shelf, 0
        placed.append((n, c, foot, x, y, cw, ch))
        x += cw
        shelf = max(shelf, ch)
    sheet = Image.new("RGBA", (sheet_w, y + shelf), (74, 79, 92, 255))
    draw = ImageDraw.Draw(sheet)
    for n, c, (fx, fy), x, y, cw, ch in placed:
        ox, oy = x + (cw - c.width) // 2, y + ch - 18 - c.height
        sheet.alpha_composite(c, (ox, oy))
        # The foot, a red tick, so an origin off its edge shows.
        draw.line((ox + fx - 3, oy + fy, ox + fx + 3, oy + fy), fill=(255, 40, 40))
        draw.line((ox + fx, oy + fy - 3, ox + fx, oy + fy + 3), fill=(255, 40, 40))
        draw.text((x + 4, y + ch - 14), n + (" (flat)" if kit[n]["flat"] else ""), fill="white")
    sheet.convert("RGB").save(path)
