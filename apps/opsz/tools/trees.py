"""Bake original OPSZ tree drawings at the character art's pixel scale."""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path


WIDTH = 320
HEIGHT = 360
SHADOW_HEIGHT = 160
GROUND = 330
VARIANTS = 8
OUT = Path(__file__).resolve().parents[1] / "game" / "art" / "trees.png"
SHADOW_OUT = OUT.with_name("tree_shadows.png")

WOOD = (
    (37, 53, 65, 255),
    (59, 69, 73, 255),
    (85, 83, 76, 255),
    (119, 105, 85, 255),
    (153, 129, 95, 255),
)
LEAF = (
    (16, 39, 52, 255),
    (29, 65, 66, 255),
    (48, 94, 66, 255),
    (75, 126, 69, 255),
    (112, 157, 77, 255),
    (159, 183, 91, 255),
)


def noise(x: int, y: int, seed: int) -> float:
    value = (x * 73856093) ^ (y * 19349663) ^ (seed * 83492791)
    value &= 0xFFFFFFFF
    value ^= value >> 15
    value = (value * 2246822519) & 0xFFFFFFFF
    value ^= value >> 13
    return value / 0xFFFFFFFF


class Canvas:
    def __init__(self) -> None:
        self.data = bytearray(WIDTH * HEIGHT * 4)

    def dot(self, x: int, y: int, color: tuple[int, int, int, int]) -> None:
        if 0 <= x < WIDTH and 0 <= y < HEIGHT:
            at = (y * WIDTH + x) * 4
            self.data[at : at + 4] = bytes(color)

    def filled(self, x: int, y: int) -> bool:
        return 0 <= x < WIDTH and 0 <= y < HEIGHT and self.data[(y * WIDTH + x) * 4 + 3] != 0

    def stroke(
        self,
        start: tuple[float, float],
        end: tuple[float, float],
        root: float,
        tip: float,
        bend: float,
        seed: int,
    ) -> None:
        dx, dy = end[0] - start[0], end[1] - start[1]
        steps = max(1, math.ceil(math.hypot(dx, dy) * 1.6))
        for step in range(steps + 1):
            t = step / steps
            bow = math.sin(t * math.pi) * bend
            cx = start[0] + dx * t + bow
            cy = start[1] + dy * t - abs(bow) * 0.13
            radius = root + (tip - root) * t + math.sin(t * math.pi) * root * 0.11
            radius = max(radius, 0.65)
            for y in range(math.floor(cy - radius), math.ceil(cy + radius) + 1):
                for x in range(math.floor(cx - radius), math.ceil(cx + radius) + 1):
                    if (x - cx) ** 2 + (y - cy) ** 2 > radius**2:
                        continue
                    across = (x - cx) / radius
                    tone = 4 if across < -0.55 else 3 if across < -0.12 else 2
                    if across > 0.42:
                        tone = 1
                    if across > 0.78 and radius > 3:
                        tone = 0
                    if radius > 3 and noise(x // 3, y // 11, seed) > 0.97:
                        tone = max(tone - 1, 0)
                    self.dot(x, y, WOOD[tone])

    def leaves(
        self,
        center: tuple[float, float],
        wide: float,
        high: float,
        seed: int,
        front: bool,
    ) -> None:
        cx, cy = center
        for y in range(math.floor(cy - high - 3), math.ceil(cy + high + 3)):
            for x in range(math.floor(cx - wide - 3), math.ceil(cx + wide + 3)):
                if not (0 <= x < WIDTH and 0 <= y < HEIGHT):
                    continue
                nx, ny = (x - cx) / wide, (y - cy) / high
                angle = math.atan2(ny, nx)
                rim = 1 + 0.075 * math.sin(7 * angle + seed) + 0.045 * math.sin(13 * angle - seed)
                rim += (noise(x // 4, y // 4, seed) - 0.5) * 0.09
                depth = nx * nx + ny * ny
                if depth > rim * rim:
                    continue
                patch = noise(x // 7, y // 7, seed + 21)
                if depth > 0.66 and patch < 0.075:
                    continue
                light = -ny * 1.45 - nx * 0.5 + (patch - 0.5) * 0.85
                tone = max(0, min(5, round(2.7 + light)))
                if not front:
                    tone = max(0, tone - 1)
                if ny > 0.3 and depth > 0.55:
                    tone = max(0, tone - 1)
                if depth > 0.72 and noise(x // 3, y // 3, seed + 51) < 0.12:
                    tone = max(0, tone - 1)
                self.dot(x, y, LEAF[tone])

        for leaf in range(round(wide * high / 38)):
            px = cx + (noise(seed, leaf, 61) * 1.7 - 0.85) * wide
            py = cy + (noise(seed, leaf, 62) * 1.7 - 0.85) * high
            nx, ny = (px - cx) / wide, (py - cy) / high
            if nx * nx + ny * ny > 0.72:
                continue
            tone = max(1, min(5, round(3.3 - ny * 1.3 - nx * 0.5)))
            if not front:
                tone = max(1, tone - 1)
            color = LEAF[tone]
            length = 3 + round(noise(seed, leaf, 63) * 3)
            direction = -1 if noise(seed, leaf, 64) < 0.5 else 1
            for along in range(length):
                x = round(px + direction * along)
                y = round(py - along * 0.45)
                for across in range(1 if along == 0 or along == length - 1 else 2):
                    if self.filled(x, y + across):
                        self.dot(x, y + across, color)


def grow(seed: int) -> Canvas:
    canvas = Canvas()
    kind = seed % 3
    spread = (1.07, 0.79, 0.94)[kind]
    lift = (0.86, 1.16, 1.02)[kind]
    girth = (1.15, 0.82, 1.0)[kind]
    lean = (noise(seed, 0, 1) - 0.5) * 23
    sway = (noise(seed, 0, 2) - 0.5) * 7
    top = 88 - (lift - 1) * 27

    def stem(y: float) -> float:
        t = (GROUND - y) / (GROUND - top)
        return WIDTH / 2 + lean * t + math.sin(t * math.pi * 1.3) * sway

    boughs = []
    leaf_sites = []
    for level, height in enumerate((249, 216, 181, 149, 121)):
        y = height + (noise(seed, level, 12) - 0.5) * 20
        side = -1 if noise(seed, level, 16) < 0.5 else 1
        reach = (67 + noise(seed, level, 3) * 43) * spread
        rise = (25 + noise(seed, level, 4) * 37) * lift
        start = (stem(y), y)
        end = (start[0] + side * reach, y - rise)
        fork = (start[0] + side * reach * 0.55, y - rise * 0.46)
        minor = (fork[0] - side * reach * 0.14, fork[1] - rise * 0.72)
        upper = (end[0] - side * 19, end[1] - 31)
        outer = (end[0] + side * 19, end[1] - 12)
        boughs.append((start, end, fork, minor, upper, outer, side, level))
        for along, offset in ((0.43, -14), (0.61, -8), (0.76, 5), (0.88, -10), (1.02, 3)):
            spot = (start[0] + side * reach * along, y - rise * along + offset)
            leaf_sites.append((spot, side))
        leaf_sites.extend(((minor, -side), (upper, -side), (outer, side)))

    leaf_sites += [
        ((stem(top + 38) - 19, top + 23), -1),
        ((stem(top + 33) + 18, top + 17), 1),
        ((stem(top + 10), top - 4), 0),
    ]

    for index, (spot, side) in enumerate(leaf_sites):
        wide = (22 + noise(seed, index, 6) * 11) * (0.88 if kind == 1 else 1)
        high = 19 + noise(seed, index, 7) * 12
        canvas.leaves(spot, wide, high, seed * 97 + index, False)

    for root in range(5):
        side = -1 if root % 2 == 0 else 1
        reach = 16 + root * 5 + noise(seed, root, 8) * 9
        start = (stem(319) + side * (root % 3) * 3, 317 + root % 2 * 3)
        canvas.stroke(start, (stem(GROUND) + side * reach, 335), 8 * girth, 0.7, side * 3, seed + root)
    for start, end, fork, minor, upper, outer, side, level in boughs:
        canvas.stroke(start, end, (5.6 - level * 0.45) * girth, 1.5, side * 7, seed + level)
        canvas.stroke(fork, minor, (2.8 - level * 0.19) * girth, 0.8, -side * 4, seed + level + 13)
        canvas.stroke(end, upper, 1.9, 0.65, -side * 3, seed + level + 29)
        canvas.stroke(end, outer, 1.6, 0.65, side * 4, seed + level + 37)
    canvas.stroke((stem(GROUND), GROUND), (stem(top), top), 13 * girth, 3.0, sway * 0.25, seed)
    canvas.stroke((stem(top + 31), top + 31), (stem(top) - 27, top - 25), 3.1, 0.75, -4, seed + 47)
    canvas.stroke((stem(top + 35), top + 35), (stem(top) + 25, top - 29), 2.8, 0.75, 4, seed + 53)
    for index, (spot, side) in enumerate(leaf_sites):
        if index % 3 == 0:
            continue
        wide = 13 + noise(seed, index, 10) * 11
        high = 12 + noise(seed, index, 11) * 8
        center = (spot[0] + side * 3, spot[1] - 5)
        canvas.leaves(center, wide, high, seed * 137 + index, True)
    return canvas


def chunk(label: bytes, data: bytes) -> bytes:
    body = label + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))


def shadow(tree: Canvas) -> bytearray:
    mask = bytearray(WIDTH * SHADOW_HEIGHT)
    leaf_colors = {bytes(color) for color in LEAF}
    for y in range(0, 265):
        for x in range(WIDTH):
            at = (y * WIDTH + x) * 4
            if bytes(tree.data[at : at + 4]) not in leaf_colors:
                continue
            projected_x = round(x + (GROUND - y) * 0.19 - 18)
            projected_y = round(80 + (y - 135) * 0.48)
            if 0 <= projected_x < WIDTH and 0 <= projected_y < SHADOW_HEIGHT:
                mask[projected_y * WIDTH + projected_x] = 1
    pixels = bytearray(WIDTH * SHADOW_HEIGHT * 4)
    for y in range(SHADOW_HEIGHT):
        for x in range(WIDTH):
            filled = 0
            for ny in range(max(0, y - 2), min(SHADOW_HEIGHT, y + 3)):
                for nx in range(max(0, x - 2), min(WIDTH, x + 3)):
                    filled += mask[ny * WIDTH + nx]
            if filled:
                at = (y * WIDTH + x) * 4
                pixels[at : at + 4] = bytes((12, 26, 28, round(59 * filled / 25)))
    return pixels


def write_png(path: Path, width: int, height: int, pixels: bytearray) -> None:
    stride = width * 4
    raw = b"".join(b"\0" + pixels[y * stride : (y + 1) * stride] for y in range(height))
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(png)


def save() -> None:
    atlas = bytearray(WIDTH * VARIANTS * HEIGHT * 4)
    shadows = bytearray(WIDTH * VARIANTS * SHADOW_HEIGHT * 4)
    for variant in range(VARIANTS):
        tree = grow(variant)
        image = tree.data
        shade = shadow(tree)
        for y in range(HEIGHT):
            source = y * WIDTH * 4
            target = (y * WIDTH * VARIANTS + variant * WIDTH) * 4
            atlas[target : target + WIDTH * 4] = image[source : source + WIDTH * 4]
        for y in range(SHADOW_HEIGHT):
            source = y * WIDTH * 4
            target = (y * WIDTH * VARIANTS + variant * WIDTH) * 4
            shadows[target : target + WIDTH * 4] = shade[source : source + WIDTH * 4]
    write_png(OUT, WIDTH * VARIANTS, HEIGHT, atlas)
    write_png(SHADOW_OUT, WIDTH * VARIANTS, SHADOW_HEIGHT, shadows)


if __name__ == "__main__":
    save()
