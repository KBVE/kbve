"""Takes the painted pieces off their checkerboard, as an index into COLORS for each
quarter pixel of the art (0 is nothing).

    uvx --with pillow --with numpy python pieces.py <8x atlas.png> ../src/pieces.bin

pieces.bin holds u16 width and height, little-endian, then a byte for each.
"""

import struct
import sys

import numpy as np
from PIL import Image

# The art is at eight times its size, and its grid starts here. It is kept finer than it is
# drawn, so that a piece that is turned has clean edges.
LEFT, TOP, STEP = 6, 5, 2
COLORS = ["32163e", "432151", "73265f", "ab1d63", "d1497d", "fa2a7b", "ea94cb", "ffc9e0", "ffffff", "42a2ff", "48d6ff"]

art, out = sys.argv[1:]
image = np.array(Image.open(art).convert("RGB")).astype(int)[TOP + STEP // 2 :: STEP, LEFT + STEP // 2 :: STEP]
index = np.zeros(image.shape[:2], np.uint8)
for i, color in enumerate(COLORS):
    index[(image == [int(color[j : j + 2], 16) for j in (0, 2, 4)]).all(axis=2)] = i + 1
stray = {tuple(p) for p in image[index == 0]} - {(192, 192, 192), (128, 128, 128)}
assert not stray, f"colors not known: {stray}"
open(out, "wb").write(struct.pack("<HH", index.shape[1], index.shape[0]) + index.tobytes())
print(index.shape[::-1], int((index > 0).sum()), "painted")
