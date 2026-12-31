"""Comic balloons and their lettering, drawn over rendered frames: plain
Python on Pillow, no Blender, so a promo, a page or the game's balloon art
draw them the same way.

A balloon's kind is a kbve.dialogue.v1 DialogueBubble by its short name --
speech, thought, shout, whisper, narration, system -- so a shot and a
dialogue node speak of balloons in one vocabulary. A balloon is laid out once
for a whole motion and stays put; only its tail moves, reaching for the
speaker's mouth in each frame.

    from balloon import Balloon
    b = Balloon("Kill h0lybyte now!", kind="shout", locale="en")
    b.place((W, H), mouths)          # every frame's mouth, in pixels
    layer = b.draw(mouths[i])        # RGBA, the size the frames are
"""
import os
import math
import random

from PIL import Image, ImageDraw, ImageFont, features

KINDS = ("speech", "thought", "shout", "whisper", "narration", "system")

# Lettering by locale, as schemas/i18n/locales/locales.json lists them. Latin
# is the game's own, so a promo is lettered as a scene is; the others are the
# system's until the game has its own. Hiragino Maru Gothic is rounded enough
# to sit in a balloon.
FONTS = {
    "latin": (os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "game", "assets", "fonts", "ComicNeue-Bold.ttf"), 0),
    "ja": ("/System/Library/Fonts/ヒラギノ丸ゴ ProN W4.ttc", 1),
    "hi": ("/System/Library/Fonts/Kohinoor.ttc", 3),
}
# Scripts whose letters join and reorder need a shaper; without one Pillow
# draws them in the wrong order, which is worse than not drawing them.
SHAPED = {"hi"}
# Scripts that wrap between characters rather than at spaces.
UNSPACED = {"ja"}

INK = (12, 10, 14, 255)
PAPER = (255, 255, 250, 255)
SCALE = 2  # drawn at twice the size and shrunk, for clean edges


def font_for(locale, size):
    path, index = FONTS.get(locale, FONTS["latin"])
    if not os.path.isfile(path):
        raise RuntimeError(f"balloon: no font for {locale} at {path}")
    return ImageFont.truetype(path, size, index=index)


class Balloon:
    def __init__(self, text, kind="speech", locale="en", width=0.56, size=0.07, seed=7, padding=0.035):
        if kind not in KINDS:
            raise ValueError(f"balloon: no kind {kind!r}; one of {', '.join(KINDS)}")
        if locale in SHAPED and not features.check("raqm"):
            raise RuntimeError(f"balloon: {locale} needs Pillow built with raqm to shape its letters")
        self.text, self.kind, self.locale = text, kind, locale
        self.width, self.size, self.seed, self.padding = width, size, seed, padding
        self.placed = None

    # -- layout -----------------------------------------------------------

    def _lines(self, draw, font, width):
        # Comics letter in capitals; scripts without case are left as they are.
        text = self.text.upper() if self.locale not in UNSPACED and self.locale not in SHAPED else self.text
        units = list(text) if self.locale in UNSPACED else text.split()
        joiner = "" if self.locale in UNSPACED else " "
        lines, cur = [], ""
        for unit in units:
            trial = (cur + joiner + unit) if cur else unit
            if draw.textlength(trial, font=font) <= width or not cur:
                cur = trial
            else:
                lines.append(cur)
                cur = unit
        return lines + [cur]

    def place(self, frame_size, mouths, side=None):
        """Lays the balloon out for frames of `frame_size` whose speaker's
        mouth is at `mouths` (pixels, one per frame): beside the mouths'
        average, on the roomier side unless `side` (-1 left, 1 right) is
        given, its lower edge clear above the highest mouth."""
        W, H = frame_size
        w, h = W * SCALE, H * SCALE
        probe = ImageDraw.Draw(Image.new("RGBA", (8, 8)))
        inner = {"shout": 0.84, "thought": 0.93}.get(self.kind, 1.0)
        margin = 1.3 if self.kind == "shout" else 1.12
        # The lettering shrinks until the whole balloon, spikes and all, fits
        # the panel: a long line or a longer language is never cut off.
        for shrink in (1.0, 0.92, 0.85, 0.78, 0.72, 0.66, 0.6, 0.55, 0.5):
            font = font_for(self.locale, int(w * self.size * shrink))
            lines = self._lines(probe, font, w * self.width * shrink)
            line_h = font.size * 1.12
            text_w = max(probe.textlength(t, font=font) for t in lines)
            text_h = line_h * len(lines)
            # The text block's corners clear the ellipse: half its size times
            # root two, plus a margin; a burst's valleys and a cloud's
            # scallops cut further in, so they are given that back.
            margin_px = w * self.padding * shrink
            rx = (text_w * 0.5 * 1.42 + margin_px) / inner
            ry = (text_h * 0.5 * 1.42 + margin_px) / inner
            if self.kind in ("narration", "system"):
                rx, ry = text_w * 0.5 + w * 0.04, text_h * 0.5 + w * 0.03
            if rx * margin * 2 <= w - 20 and ry * margin * 2 <= h * 0.45:
                break
        scaled = [(x * SCALE, y * SCALE) for x, y in mouths]
        high_y = min(y for _, y in scaled)
        mean_x = sum(x for x, _ in scaled) / len(scaled)
        side = side or (-1 if mean_x > w / 2 else 1)
        cx = min(max(mean_x + side * w * 0.28, rx * margin + 10), w - rx * margin - 10)
        cy = max(ry * margin + 10, high_y - h * 0.15 - ry * margin)
        if self.kind == "narration":
            cx, cy = w / 2, ry + w * 0.03
        self.placed = dict(W=W, H=H, w=w, h=h, font=font, lines=lines, line_h=line_h, cx=cx, cy=cy, rx=rx, ry=ry)
        self._still = self._draw_still()
        return self

    # -- drawing ----------------------------------------------------------

    def _outline(self, d, shape, edge):
        if self.kind == "whisper":
            # Dashed: every other segment of the outline left out.
            for i in range(0, len(shape), 2):
                d.line([shape[i], shape[(i + 1) % len(shape)]], fill=INK, width=edge)
        else:
            d.line(shape + [shape[0]], fill=INK, width=edge, joint="curve")

    def _shape(self):
        p = self.placed
        cx, cy, rx, ry = p["cx"], p["cy"], p["rx"], p["ry"]
        rnd = random.Random(self.seed)
        pts = []
        if self.kind == "shout":
            spikes = 20
            for i in range(spikes * 2):
                a = math.pi * 2 * i / (spikes * 2)
                r = 1.0 + rnd.uniform(0.06, 0.2) if i % 2 == 0 else 0.86 + rnd.uniform(-0.03, 0.03)
                pts.append((cx + math.cos(a) * rx * r, cy + math.sin(a) * ry * r))
        elif self.kind == "thought":
            # A cloud: scallops round an ellipse.
            bumps = 14
            for i in range(bumps * 8):
                a = math.pi * 2 * i / (bumps * 8)
                r = 1.0 + 0.09 * abs(math.sin(a * bumps / 2))
                pts.append((cx + math.cos(a) * rx * r, cy + math.sin(a) * ry * r))
        elif self.kind in ("narration", "system"):
            pts = [(cx - rx, cy - ry), (cx + rx, cy - ry), (cx + rx, cy + ry), (cx - rx, cy + ry)]
        else:
            for i in range(96):
                a = math.pi * 2 * i / 96
                pts.append((cx + math.cos(a) * rx, cy + math.sin(a) * ry))
        return pts

    def _draw_still(self, chars=None):
        """The balloon and its lettering, the first `chars` letters of it
        when typing out; laid out for the whole line, so it does not grow."""
        p = self.placed
        still = Image.new("RGBA", (p["w"], p["h"]), (0, 0, 0, 0))
        d = ImageDraw.Draw(still)
        edge = int(p["w"] * 0.011)
        shape = self._shape()
        fill = (250, 238, 190, 255) if self.kind == "narration" else PAPER
        d.polygon(shape, fill=fill)
        self._outline(d, shape, edge)
        font, line_h = p["font"], p["line_h"]
        y = p["cy"] - line_h * len(p["lines"]) / 2
        remaining = len("".join(p["lines"])) if chars is None else chars
        for full in p["lines"]:
            t = full[: max(0, remaining)]
            remaining -= len(full)
            # Placed as the whole line would be, so typing does not shift it.
            x0 = p["cx"] - d.textlength(full, font=font) / 2
            d.text((x0, y), t, font=font, fill=INK)
            # A slashed zero, as letterers draw one, so 0 never reads as O.
            for at, ch in enumerate(t):
                if ch == "0":
                    left = x0 + d.textlength(t[:at], font=font)
                    box = d.textbbox((left, y), "0", font=font)
                    k = font.size * 0.08
                    d.line([(box[2] - k, box[1] + k), (box[0] + k, box[3] - k)], fill=INK, width=max(2, int(font.size * 0.09)))
            y += line_h
        return still

    @property
    def length(self):
        return len("".join(self.placed["lines"]))

    def draw(self, mouth=None, alpha=1.0, chars=None):
        """The balloon with this frame's tail reaching for `mouth`, as an RGBA
        layer the size of the frames, at `alpha`, typed out to `chars`
        letters. Narration has no tail."""
        if self.placed is None:
            raise RuntimeError("balloon: place() before draw()")
        if alpha <= 0:
            return Image.new("RGBA", (self.placed["W"], self.placed["H"]), (0, 0, 0, 0))
        layer = self._draw(mouth, chars)
        if alpha < 1:
            a = layer.getchannel("A").point(lambda v: int(v * alpha))
            layer.putalpha(a)
        return layer

    def _typed(self, chars):
        if chars is None or chars >= self.length:
            return self._still
        cache = self.__dict__.setdefault("_typing", {})
        if chars not in cache:
            cache[chars] = self._draw_still(chars)
        return cache[chars]

    def _draw(self, mouth, chars):
        p = self.placed
        w, h, cx, cy, rx, ry = p["w"], p["h"], p["cx"], p["cy"], p["rx"], p["ry"]
        layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        if mouth is None or self.kind in ("narration", "system"):
            layer.alpha_composite(self._typed(chars))
            return layer.resize((p["W"], p["H"]), Image.LANCZOS)
        mx, my = mouth[0] * SCALE, mouth[1] * SCALE
        ang = math.atan2(my - cy, mx - cx)
        d = ImageDraw.Draw(layer)
        edge = int(w * 0.011)
        if self.kind == "thought":
            # Thought trails off in bubbles, shrinking toward the head.
            for k, f in enumerate((0.55, 0.72, 0.86)):
                bx = cx + (mx - cx) * f
                by = cy + (my - cy) * f
                r = w * (0.03 - k * 0.008)
                d.ellipse([bx - r, by - r, bx + r, by + r], fill=PAPER, outline=INK, width=max(2, edge - k))
            layer.alpha_composite(self._typed(chars))
            return layer.resize((p["W"], p["H"]), Image.LANCZOS)
        base = (cx + math.cos(ang) * rx * 0.72, cy + math.sin(ang) * ry * 0.72)
        tip = (mx - math.cos(ang) * w * 0.035, my - math.sin(ang) * w * 0.035)
        perp = (-math.sin(ang), math.cos(ang))
        half = w * 0.035
        d.polygon([(base[0] + perp[0] * half, base[1] + perp[1] * half), tip, (base[0] - perp[0] * half, base[1] - perp[1] * half)], fill=PAPER, outline=INK, width=edge)
        layer.alpha_composite(self._typed(chars))
        # Open the balloon's outline where the tail joins it.
        ImageDraw.Draw(layer).polygon(
            [
                (base[0] + perp[0] * half * 0.6, base[1] + perp[1] * half * 0.6),
                (base[0] + math.cos(ang) * rx * 0.4, base[1] + math.sin(ang) * ry * 0.4),
                (base[0] - perp[0] * half * 0.6, base[1] - perp[1] * half * 0.6),
            ],
            fill=PAPER,
        )
        return layer.resize((p["W"], p["H"]), Image.LANCZOS)


# -- balloon art for the game's UI -------------------------------------------
#
# The game draws a balloon as a nine-slice image around whatever line it
# letters, so a frame here is a rounded balloon whose edges carry the kind's
# pattern -- spikes, scallops, dashes -- at a period P. The corner arcs and the
# straight runs each hold whole periods, and every slice line falls where the
# pattern starts again, so edges tiled to any length meet their corners
# without a seam.

P = 24  # pattern period, px
BORDER = 96  # slice border, px
R = 2 * P * 2 / math.pi  # corner radius: a quarter arc of exactly 2P
INSET = BORDER - 2 * P - R  # the shape's inset from the image edge
SIDE = 2 * BORDER + 3 * P  # image size: three periods of edge to tile
UI_SCALE = 4


def _outline_points(kind):
    """The balloon's outline as (x, y, phase, normal) samples, clockwise
    from the top edge's left slice line."""
    lo, hi = INSET, SIDE - INSET
    pts = []

    def edge(x0, y0, x1, y1, n):
        length = math.hypot(x1 - x0, y1 - y0)
        steps = max(2, int(length))
        for i in range(steps):
            t = i / steps
            pts.append((x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, (t * length) % P, n))

    def arc(cx, cy, a0, n_out):
        steps = int(math.pi / 2 * R)
        for i in range(steps):
            a = a0 + (math.pi / 2) * i / steps
            nx, ny = math.cos(a), math.sin(a)
            pts.append((cx + nx * R, cy + ny * R, ((math.pi / 2) * R * i / steps) % P, (nx, ny)))

    c0, c1 = lo + R, hi - R
    edge(c0, lo, c1, lo, (0, -1))
    arc(c1, c0, -math.pi / 2, None)
    edge(hi, c0, hi, c1, (1, 0))
    arc(c1, c1, 0, None)
    edge(c1, hi, c0, hi, (0, 1))
    arc(c0, c1, math.pi / 2, None)
    edge(lo, c1, lo, c0, (-1, 0))
    arc(c0, c0, math.pi, None)
    return pts


def _offset(kind, phase):
    """How far the outline stands out from the rounded box at `phase`."""
    t = phase / P
    if kind == "shout":
        return 14 * (1 - abs(2 * t - 1))  # a spike each period
    if kind == "thought":
        return 7 * math.sin(math.pi * t)  # a scallop each period
    return 0.0


def ui_frame(kind):
    """One kind's nine-slice frame, as an RGBA image SIDE pixels square."""
    s = UI_SCALE
    img = Image.new("RGBA", (int(SIDE * s), int(SIDE * s)), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    pts = _outline_points(kind)
    shape = []
    for x, y, phase, n in pts:
        k = _offset(kind, phase)
        shape.append(((x + n[0] * k) * s, (y + n[1] * k) * s))
    fill = (250, 238, 190, 255) if kind == "narration" else (238, 240, 245, 255) if kind == "system" else PAPER
    d.polygon(shape, fill=fill)
    edge = int(4 * s)
    if kind == "whisper":
        # Dashes half a period long, so a tiled edge's dashes line up.
        run = []
        for (x, y, phase, _), at in zip(pts, shape):
            if phase < P / 2:
                run.append(at)
            elif run:
                if len(run) > 1:
                    d.line(run, fill=INK, width=edge, joint="curve")
                run = []
        if len(run) > 1:
            d.line(run, fill=INK, width=edge, joint="curve")
    else:
        d.line(shape + [shape[0]], fill=INK, width=edge, joint="curve")
    return img.resize((SIDE, SIDE), Image.LANCZOS)


def ui_tail(kind):
    """One kind's tail, base along the top edge and tip at the bottom: the
    game turns and stretches it from the balloon's edge to the mouth."""
    w, h, s = 48, 96, UI_SCALE
    img = Image.new("RGBA", (w * s, h * s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    edge = int(4 * s)
    if kind == "thought":
        for cy, r in ((22, 13), (54, 9), (80, 6)):
            d.ellipse([(w / 2 - r) * s, (cy - r) * s, (w / 2 + r) * s, (cy + r) * s], fill=PAPER, outline=INK, width=edge)
        return img.resize((w, h), Image.LANCZOS)
    if kind == "shout":
        left = [(4, 0), (14, 30), (8, 34), (20, 64), (16, 68), (24, 96)]
        right = [(44, 0), (32, 26), (38, 30), (28, 58), (32, 62), (24, 96)]
    else:
        left = [(6, 0), (24, 96)]
        right = [(42, 0), (24, 96)]
    poly = [(x * s, y * s) for x, y in left] + [(x * s, y * s) for x, y in reversed(right)]
    d.polygon(poly, fill=PAPER)
    for side in (left, right):
        line = [(x * s, y * s) for x, y in side]
        if kind == "whisper":
            for a, b in zip(line[:1], line[1:]):
                for k in range(0, 10, 2):
                    p0 = (a[0] + (b[0] - a[0]) * k / 10, a[1] + (b[1] - a[1]) * k / 10)
                    p1 = (a[0] + (b[0] - a[0]) * (k + 1) / 10, a[1] + (b[1] - a[1]) * (k + 1) / 10)
                    d.line([p0, p1], fill=INK, width=edge)
        else:
            d.line(line, fill=INK, width=edge, joint="curve")
    return img.resize((w, h), Image.LANCZOS)


def write_ui(out_dir):
    import json
    import os

    os.makedirs(out_dir, exist_ok=True)
    kinds = {}
    for kind in KINDS:
        ui_frame(kind).save(os.path.join(out_dir, f"{kind}.png"))
        entry = {
            "frame": f"{kind}.png",
            "border": BORDER,
            # Patterned edges repeat; plain ones may stretch.
            "sides": "tile" if kind in ("shout", "thought", "whisper") else "stretch",
            "center": "stretch",
            # Where letters may go, in from each side of the drawn frame.
            "content_inset": int(INSET + 14 + P),
        }
        if kind not in ("narration", "system"):
            ui_tail(kind).save(os.path.join(out_dir, f"{kind}_tail.png"))
            entry.update(tail=f"{kind}_tail.png", tail_base=36)
        kinds[kind] = entry
    meta = {"size": SIDE, "period": P, "kinds": kinds, "note": "kinds are kbve.dialogue.v1 DialogueBubble by short name"}
    with open(os.path.join(out_dir, "balloons.json"), "w") as f:
        json.dump(meta, f, indent=1)
    return kinds


if __name__ == "__main__":
    import sys

    if len(sys.argv) == 3 and sys.argv[1] == "--ui":
        for kind in write_ui(sys.argv[2]):
            print("balloon: ui", kind)
    else:
        sys.exit("usage: balloon.py --ui <dir>")
