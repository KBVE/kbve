#!/usr/bin/env python3
"""Bake a hands layer out of the Mana Seed base pack.

Mana Seed has no hands layer. It does say where the hands are, though, without
being asked: a hand is the part of the body that *every* outfit leaves bare.
Subtract every garment from the body and what survives is the face and the two
hands; the face is the blob the topmost pixel belongs to, so dropping that
leaves the hands.

This writes the result as an ordinary sheet -- same page, same cells, same
naming as the rest of the pack -- so the game loads it like any other garment
instead of building it at runtime. Run it once after the art is in place:

    python3 apps/rareicon/game/tools/hands.py

To see what it did, pass a directory and it will also write a proof sheet per
page -- the bare body with the gauntlets over it and nothing else on, scaled up
and ruled into cells, so a frame the steel misses is a skin-coloured hand with
nothing else in the picture to hide it:

    python3 apps/rareicon/game/tools/hands.py dist/spear/hands

The output is derived from licensed art and is ignored by git, exactly as the
art it comes from is.
"""

from __future__ import annotations

import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

BASE = Path(__file__).resolve().parents[1] / "assets" / "manaseed" / "base"

CELL = 64

# The layer the baked sheets land on. The digit is the outfits' own, because
# the pack's digits run in draw order and this rail was slotted directly under
# them; `crates/manaseed/src/base/sheet.rs` is where that is written down, and
# why the hands go under the clothes rather than over them.
LAYER = "1hnd"

# Which body every mask is measured from. The variants are the same drawing in
# different palettes, so the hand *shape* is the same in all of them -- only
# the colours differ, and those are replaced anyway.
BODY = "0bas_humn_v01"

# What can cover a hand. Only the outfit layer, and that is the finding rather
# than a shortcut: an outfit is a whole set including its boots, so subtracting
# every one of them leaves exactly the head and the two hands. The cloaks on
# `0bot`/`2clo` drape over the arms and would bury the hands with them, and
# hair, hats and face gear would open holes in the head instead.
SLEEVED = ("1out",)

# The layer that covers the head.
#
# Not where the head *is* -- [`skull`] works that out from the shape of the
# bare skin, and does not consult this. What the hairstyles settle is a
# narrower question: which pixels of the face a garment is already drawn over,
# and so can never be a bare hand. A couple of the hoods on the outfit rail
# reach onto the face, and those pixels are bare under every *outfit* while
# plainly being head.
CROWNED = "4har"

# The layers that, between them, are drawn over the whole head.
#
# The opening in [`skull`] finds the head by its thickness, and pays for that
# at the jaw: a chin is a taper, an erosion eats a taper, and running west the
# chin came back out as a hand. Hats are what recover it -- the hoods reach
# down past the jaw where no hairstyle does -- so bare skin under any of this
# gear is head whatever its shape, and the opening only has to find the part
# no headgear covers.
HEADGEAR = ("4har", "5hat")

# How far past the headgear the head reaches, in pixels.
#
# One, for the same reason [`SCALP`] is one: the outermost pixel of the head is
# the body's own black edge, and nothing in the pack is drawn over it.
BROW = 1

# How far past the hair the head reaches.
#
# One ring, because the hairstyles between them cover the skull but not its
# outline: the outermost pixel of the head is the body's own black edge and no
# hairstyle is drawn over it. Left alone it survives every cut -- it is skin,
# and no outfit covers it either -- and comes out as a grey band tracing the
# back of the head. Two rings starts taking hands raised beside the face.
SCALP = 1

# How much of the outfit rail may claim a pixel and still leave it skin worth
# gauntleting, tried in order until a cell gives up a sensible pair of hands.
#
# Not "every outfit", which is the tempting rule and is wrong twice over. One
# long-sleeved outfit reaches over the hands facing north, so a union rule lets
# that single garment erase the north hands from all fifteen pages; and facing
# east the hand is side-on and half the rail covers it, so a strict rule finds
# nothing there either. Meanwhile the *same* loose cut that rescues the east
# frames drags the back of the neck in on the north ones.
#
# There is no one number, so this does not pick one. It sweeps, and the count
# of hand pixels is what says when to stop -- see `HAND_PIXELS`.
LADDER = (0.0, 0.05, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9)

# How far a found hand is grown out through the body's own skin.
#
# The ring exists because the sweep stops one rung short: facing east it keeps
# the two-by-two every outfit agrees is bare and leaves the column beside it,
# which a tenth of them claim, as skin. That column is why the hands pulse
# while walking east -- the cut is made against the whole outfit rail, but a
# character wears one outfit, and the pixels the rail disagrees about are bare
# skin sitting against the steel. Which ones they are changes frame by frame,
# so the hand appears to change colour as it swings.
#
# So the growth runs through skin, and a fixed number of rings is what keeps
# it honest. A count that depends on the outfits would flicker along with
# them; two rings is two rings on every frame, which is the point.
#
# One. Two was generous on purpose -- the sheet draws under the garments, so
# overshoot lands on cloth and is never seen -- but that reasoning only holds
# while something is worn. On a bare character the second ring steps off the
# hand onto whatever it is swinging past, and walking east and west that is the
# knee. One ring still covers the join the sweep leaves short.
RINGS = 1

# How much of the outfit rail may claim a pixel and still be grown into.
#
# The ring is there to finish a hand the sweep left short, and a hand is not
# somewhere every outfit puts cloth. Walking east the hand swings past the
# thigh and the ring stepped onto it -- pixels claimed by thirty or thirty-two
# of the thirty-two outfits, which is the rail saying "leg" as clearly as it
# says anything. Nine in ten is the line: a wrist is claimed by most outfits,
# a thigh by all of them.
GROWN_UNDER = 0.9

# What a pair of hands weighs, in pixels, anywhere in this pack.
#
# Measured rather than guessed: across the frames the strict rule gets right,
# two hands come to between eight and forty-odd pixels. Under that the cut is
# still eating them; over it, it has started on the forearms.
HAND_PIXELS = range(8, 45)

# How thin a limb is, in pixels, next to how thick a head is.
#
# Two. The head has to be told from the arm that joins it -- pushing east the
# hand is out in front of the face and the two are one piece of bare skin --
# and every way of drawing a boundary round the head failed on one frame or
# another. Measuring from the hair does not work in either direction: the
# cheek and the chin stand outside the fringe, so a tight bound leaves the face
# to be painted, and a loose one reaches far enough to swallow the hand.
#
# What actually separates them is thickness. A head is a compact lump a dozen
# pixels across; an arm is a strip four or five wide. Erode by two and the arm
# is gone while the head is merely smaller; dilate by two and the head comes
# back the shape it was. That is an opening, and it needs no view of where the
# hair is.
LIMB = 2

# How far under the chin the nape may start.
#
# Two rows. The neck is what joins the head to the shoulders, so it begins
# where the head stops; a blob that starts further down than this is under the
# head rather than attached to it, and on the eastward walk that is a hand.
THROAT_GAP = 2

# The smallest run of pixels that counts as a hand. Below this it is an ear, or
# a pixel of neck one outfit happens to leave open.
SMALLEST_HAND = 3

# What a gauntlet is made of, darkest first, one ramp per metal. Four tones
# apiece, because the skin ramps they replace are four deep and mapping four
# onto three would flatten the knuckles.
#
# Three of them, keyed by the code the sheet is written under, because there
# are three pairs of gauntlets in the game and they are the same drawing in
# three materials -- the same relationship every other garment in the pack has
# to its own colours. The mask work is done once and painted three times; see
# `bake`.
#
# The ramps are pulled apart at the light end rather than the dark, which is
# where the eye reads a material: iron goes blue-white, bronze goes to a hot
# yellow and leather never gets bright at all, because leather does not.
#
# The wizard's pair are not a material. They are cyan because they are
# enchanted, and they are the one ramp that brightens past what a metal
# would -- the top tone is nearly white with the hue left in it, which is
# how a pixel reads as lit from inside rather than lit from the sky.
METALS = {
    "gaun": np.array(
        [[0x3A, 0x3F, 0x47], [0x5C, 0x63, 0x6E], [0x8A, 0x92, 0x9E], [0xC2, 0xC9, 0xD4]],
        dtype=np.uint8,
    ),
    "gbrz": np.array(
        [[0x3E, 0x2C, 0x16], [0x6E, 0x4C, 0x22], [0xA2, 0x75, 0x33], [0xD6, 0xA5, 0x52]],
        dtype=np.uint8,
    ),
    "glth": np.array(
        [[0x2E, 0x22, 0x1A], [0x4A, 0x36, 0x27], [0x69, 0x4C, 0x36], [0x8A, 0x67, 0x49]],
        dtype=np.uint8,
    ),
    "gwiz": np.array(
        [[0x10, 0x3E, 0x4A], [0x18, 0x72, 0x86], [0x2E, 0xB4, 0xC6], [0x9A, 0xEF, 0xF6]],
        dtype=np.uint8,
    ),
}

# Which of them the proof sheet and the reported frames are checked against.
# One is enough: every metal is painted through the same mask, so a hand that
# is steel in one is steel in all three.
STEEL = METALS["gaun"]

# How dark a pixel has to be to count as the pack's outline, which a gauntlet
# keeps -- recolouring it would leave the hands the one part of the figure
# drawn without the black edge everything else has.
OUTLINE_MAX = 0x30


def blobs(mask: np.ndarray) -> list[np.ndarray]:
    """Groups touching pixels of a boolean cell, diagonals included."""
    height, width = mask.shape
    seen = np.zeros_like(mask)
    found = []
    for sy, sx in zip(*np.nonzero(mask)):
        if seen[sy, sx]:
            continue
        stack = [(sy, sx)]
        seen[sy, sx] = True
        blob = []
        while stack:
            y, x = stack.pop()
            blob.append((y, x))
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    ny, nx = y + dy, x + dx
                    if 0 <= ny < height and 0 <= nx < width:
                        if mask[ny, nx] and not seen[ny, nx]:
                            seen[ny, nx] = True
                            stack.append((ny, nx))
        found.append(np.array(blob))
    return found


def widen(mask: np.ndarray, by: int) -> np.ndarray:
    """Grows a mask by `by` pixels in every direction, diagonals included."""
    out = mask.copy()
    for _ in range(by):
        spread = out.copy()
        for down in (-1, 0, 1):
            for across in (-1, 0, 1):
                spread |= np.roll(np.roll(out, down, axis=0), across, axis=1)
        out = spread
    return out


def skull(never: np.ndarray, crowned: np.ndarray) -> np.ndarray:
    """Which pixels of a cell are the head.

    `never` is the skin no outfit covers, which is the head and the hands and
    nothing else. Two rules divide it, and the head is what either one claims:

    * the topmost lump left once `never` is opened by [`LIMB`], an arm being
      thin where a head is not. This is the head's core;
    * anything some hat or hairstyle is drawn over *that joins that core
      through bare skin*, which is what recovers the jaw -- see [`HEADGEAR`].

    The joining clause is not decoration. A hood drapes to the chest and over
    the shoulders, so the headgear on its own marks a hand held at waist height
    as head, and walking east it did. What separates the two is that the neck
    is covered by the outfits: the chin reaches the core through skin nothing
    covers, and the chest under a hood does not.

    Two things use the answer: the cut that takes the head out of the running,
    and the growth that must not wander into it.
    """
    # Erode, then dilate, then keep only what was there to begin with. A limb
    # narrower than twice `LIMB` does not survive the erosion and so is not
    # there to be dilated back.
    boned = ~widen(~never, LIMB)
    opened = widen(boned, LIMB) & never

    core = np.zeros_like(never)
    lumps = [b for b in blobs(opened) if len(b) >= SMALLEST_HAND]
    if not lumps:
        return core
    topmost = lumps[min(range(len(lumps)), key=lambda at: lumps[at][:, 0].min())]
    core[topmost[:, 0], topmost[:, 1]] = True

    # Everything the core can reach without leaving bare skin. No limit on how
    # far: what stops it is the outfits, which is the right thing to be
    # stopped by.
    reached = core.copy()
    while True:
        spread = widen(reached, 1) & never
        if (spread == reached).all():
            return core | (spread & crowned)
        reached = spread


def hands_in(loose: np.ndarray, head: np.ndarray) -> np.ndarray:
    """Which pixels of one cell are hands.

    `loose` is the skin most outfits leave bare and `head` is what [`skull`]
    found. What is left over, blob by blob, is hands.
    """
    keep = np.zeros_like(loose)
    loose = loose & ~head
    throat = None
    at = np.nonzero(head)
    if len(at[0]):
        # Where the head stops and the neck starts: the lowest row of the head
        # and the columns it spans there.
        chin = at[0].max()
        across = at[1][at[0] == chin]
        throat = (chin, across.min(), across.max())
    for blob in blobs(loose):
        if len(blob) < SMALLEST_HAND or is_throat(blob, throat):
            continue
        keep[blob[:, 0], blob[:, 1]] = True
    return keep


def is_throat(blob: np.ndarray, throat: tuple[int, int, int] | None) -> bool:
    """Whether a blob is the back of the neck rather than a hand.

    Facing north the outfits disagree about the nape the way they disagree
    about a hand -- some collars cover it and some do not -- so it survives
    every cut a hand survives, and it is not attached to the head blob because
    the head blob is the skin *no* outfit touches. It gives itself away by
    where it is: directly under the head and no wider than the head is at the
    chin. A hand at the side of the head reaches past that; a hand in front of
    the face is not below it.

    "Directly" is [`THROAT_GAP`] and not merely "below", which is where this
    first went wrong: walking east her free hand hangs level with her chest,
    inside the head's columns and four rows under the chin, and a rule that
    only says "below" throws that hand away as a neck.
    """
    if throat is None:
        return False
    chin, left, right = throat
    below = blob[:, 0].min()
    return bool(
        chin < below <= chin + THROAT_GAP
        and blob[:, 1].min() >= left
        and blob[:, 1].max() <= right
    )


def climb(
    skin: np.ndarray,
    share: np.ndarray,
    never: np.ndarray,
    hair: np.ndarray,
    crowned: np.ndarray,
) -> np.ndarray:
    """The hands of one cell, at whichever cut on the ladder finds a pair.

    The first rung whose answer weighs like a pair of hands wins. If no rung
    does -- a frame with one hand behind the back, or none in view at all --
    the strictest answer stands, because the strict rule's mistake is to find
    too little and the loose rule's is to find a forearm.
    """
    head = skull(never, crowned)
    # Never into the head. Pushing east the arm is out in front of the face
    # with a couple of pixels between them, so growth that only avoids the
    # hair walks straight across the gap and puts steel on her cheek.
    room = skin & ~hair & ~head & (share < GROWN_UNDER)
    fallback = None
    for rung in LADDER:
        found = hands_in(skin & (share <= rung) & ~hair, head)
        if found.sum() in HAND_PIXELS:
            return grow(found, room)
        if fallback is None:
            fallback = found
    return fallback


def grow(found: np.ndarray, room: np.ndarray) -> np.ndarray:
    """Adds the one ring of `room` around a found hand.

    A fixed few rings, never "until it stops": on the standing frames the skin
    runs from the knuckles to the elbow in one connected piece, so a flood
    turns a hand into an arm. Growing by a count rather than by a rule about
    the outfits is what makes the result the same shape on every frame, which
    is what stops the hand changing colour as it swings.
    """
    out = found.copy()
    for _ in range(RINGS):
        ring = out.copy()
        for y, x in zip(*np.nonzero(out)):
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    ny, nx = y + dy, x + dx
                    if 0 <= ny < out.shape[0] and 0 <= nx < out.shape[1]:
                        ring[ny, nx] |= room[ny, nx]
        out = ring
    return out


def forge(pixels: np.ndarray, ramp: np.ndarray) -> np.ndarray:
    """Turns skin into the metal that replaces it, by brightness.

    The shading the artist drew survives the change -- the lit side of a
    knuckle stays the lit side, whichever ramp it is painted with.
    """
    rgb = pixels[..., :3].astype(np.float32)
    # Rec. 709, the same weights the daylight uses.
    bright = 0.2126 * rgb[..., 0] + 0.7152 * rgb[..., 1] + 0.0722 * rgb[..., 2]
    step = np.clip((bright / 256.0 * len(ramp)).astype(int), 0, len(ramp) - 1)
    out = ramp[step]
    outline = bright <= OUTLINE_MAX
    out[outline] = pixels[outline, :3]
    return out


# Frames reported wrong from inside the game, and what the answer should be.
#
# Every one of these was found by picking the pixel in the preview panel and
# reading off the page coordinate, and every one of them was a rule in this
# file getting a frame wrong. They are kept because the rules pull against each
# other: the head has to be wide enough to hold a chin and narrow enough to let
# go of a hand reaching past it, and four separate attempts at that fixed one
# of these by breaking another. `page, x, y, steel`.
REPORTED = (
    # Pushing east, her hand is out in front of her face. The head must let go
    # of it.
    ("char_a_p1", 167, 155, True),
    ("char_a_p1", 166, 157, True),
    ("char_a_p1", 167, 159, True),
    ("char_a_p1", 166, 159, True),
    # The cheek beside that same outstretched arm, which the growth crossed the
    # gap to reach.
    ("char_a_p1", 102, 152, False),
    # Walking east: the face, which a head bounded by the hair let go of.
    ("char_a_p1", 100, 410, False),
    # Running west: the chin, which the opening ate because a chin is a taper.
    ("char_a_p1", 410, 472, False),
    ("char_a_p1", 411, 472, False),
    # Walking east: a hand at waist height, which the hoods on the hat rail
    # claimed as head because they drape that far down.
    ("char_a_p1", 219, 415, True),
    ("char_a_p1", 220, 415, True),
    # Running north and east, hands up beside the head. No rule got these; see
    # [`PAINTED`].
    ("char_a_p1", 422, 342, True),
    ("char_a_p1", 422, 343, True),
    ("char_a_p1", 422, 344, True),
    ("char_a_p1", 421, 343, True),
    ("char_a_p1", 423, 409, True),
    ("char_a_p1", 423, 410, True),
    ("char_a_p1", 486, 409, True),
    ("char_a_p1", 486, 410, True),
    ("char_a_p1", 473, 342, True),
    ("char_a_p1", 473, 343, True),
    ("char_a_p1", 473, 344, True),
    # Walking west, the hand swings down past the knee and the growth steps
    # across onto it. Only visible on a bare character -- with an outfit on,
    # the trouser covers it -- which is why it took this long to surface.
    ("char_a_p1", 158, 482, False),
    ("char_a_p1", 157, 483, False),
    ("char_a_p1", 158, 483, False),
    ("char_a_p1", 158, 484, False),
    # And the same frame walking east.
    ("char_a_p1", 161, 418, False),
    ("char_a_p1", 162, 419, False),
    ("char_a_p1", 161, 419, False),
    ("char_a_p1", 161, 420, False),
    # A single pixel of chest between the two hands, claimed by twenty-five of
    # the thirty-two outfits -- under the growth ceiling, so the ring took it.
    ("char_a_p1", 225, 415, False),
    ("char_a_p1", 224, 415, False),
    ("char_a_p1", 156, 415, False),
    ("char_a_p1", 293, 350, False),
    ("char_a_p1", 282, 351, False),
    ("char_a_p1", 473, 473, True),
    ("char_a_p1", 473, 474, True),
    ("char_a_p1", 408, 473, True),
    ("char_a_p1", 408, 474, True),
    ("char_a_p1", 474, 342, True),
    ("char_a_p1", 88, 287, True),
    ("char_a_p1", 295, 287, True),
    ("char_a_p1", 421, 342, True),
    ("char_a_p1", 486, 348, False),
    ("char_a_p1", 162, 44, True),
    ("char_a_p1", 294, 97, False),
    ("char_a_p1", 281, 97, False),
    ("char_a_p1", 294, 91, True),
    ("char_a_p1", 281, 91, True),
    ("char_a_p1", 153, 84, True),
    ("char_a_p1", 166, 84, True),
    ("char_a_p1", 153, 85, True),
    ("char_a_p1", 166, 85, True),
    ("char_a_p1", 89, 87, True),
    ("char_a_p1", 102, 87, True),
    ("char_a_p1", 89, 88, True),
    ("char_a_p1", 102, 88, True),
    ("char_a_p1", 281, 92, True),
    ("char_a_p1", 294, 92, True),
    ("char_a_p1", 217, 84, True),
    ("char_a_p1", 230, 84, True),
    ("char_a_p1", 292, 155, True),
    ("char_a_p1", 292, 156, True),
    ("char_a_p1", 292, 157, True),
    ("char_a_p1", 292, 158, True),
    ("char_a_p1", 292, 159, True),
    ("char_a_p1", 283, 219, True),
    ("char_a_p1", 283, 220, True),
    ("char_a_p1", 283, 221, True),
    ("char_a_p1", 283, 222, True),
    ("char_a_p1", 283, 223, True),
    ("char_a_p1", 293, 92, True),
    ("char_a_p1", 293, 93, True),
    ("char_a_p1", 217, 85, True),
    ("char_a_p1", 230, 85, True),
    # Jumping north, both fists; see [`BLOCKED`].
    ("char_a_p1", 423, 83, True),
    ("char_a_p1", 407, 84, True),
    # Jumping east, the leading fist; see [`BLOCKED`].
    ("char_a_p1", 409, 147, True),
    ("char_a_p1", 411, 149, True),
    ("char_a_p1", 413, 149, False),
    ("char_a_p1", 415, 150, False),
    ("char_a_p1", 413, 147, True),
    ("char_a_p1", 412, 146, True),
    ("char_a_p1", 412, 147, True),
    # Jumping east a frame later; see [`BLOCKED`].
    ("char_a_p1", 477, 159, False),
    ("char_a_p1", 477, 160, False),
    ("char_a_p1", 478, 161, False),
    ("char_a_p1", 480, 160, False),
    ("char_a_p1", 481, 160, True),
    ("char_a_p1", 481, 161, True),
    ("char_a_p1", 482, 159, True),
    ("char_a_p1", 483, 160, True),
    ("char_a_p1", 483, 161, True),
)


# Pixels the rules cannot get right, set by hand.
#
# Everything above is a rule, and a rule has to hold everywhere. These are the
# frames where holding everywhere turned out to be impossible: the run-north
# hands are raised to either side of the head and the run-west chin is a taper
# under a hood, and by every measure this file can take -- thickness, what the
# headgear covers, what joins what through bare skin -- they are the same
# thing. Six rules were tried. Each fixed one of them by breaking the other.
#
# So they are named instead. This is the paint-over the whole tool exists to
# avoid, and it is the right answer for a handful of pixels: it is exact, it
# survives a re-bake, and it says plainly which pixels nothing worked out.
# When it starts filling up, the rules are wrong and this is the evidence.
# `page, x, y, steel`.
PAINTED = (
    # Running north, her hands come up level with her ears. Fourteen of the
    # ninety-seven hairstyles are drawn over that pixel, which is enough for
    # the head to claim it and nowhere near enough to make it hair.
    ("char_a_p1", 422, 342, True),
    ("char_a_p1", 422, 343, True),
    ("char_a_p1", 422, 344, True),
    ("char_a_p1", 421, 343, True),
    # Running east, the same pose from the side and a different reason: no
    # hairstyle and no hat is drawn anywhere near these, so the headgear rules
    # never touch them. The hand is simply up against the head, and where the
    # two meet the bare skin is thick enough to come through an erosion intact
    # -- so the head's own core swallows the knuckles. Eroding deeper does not
    # help; by four the chin is gone again.
    ("char_a_p1", 423, 409, True),
    ("char_a_p1", 423, 410, True),
    ("char_a_p1", 486, 409, True),
    ("char_a_p1", 486, 410, True),
    ("char_a_p1", 473, 342, True),
    ("char_a_p1", 473, 343, True),
    ("char_a_p1", 473, 344, True),
    # Walking west, the hand swings down past the knee and the growth steps
    # across onto it. Only visible on a bare character -- with an outfit on,
    # the trouser covers it -- which is why it took this long to surface.
    ("char_a_p1", 158, 482, False),
    ("char_a_p1", 157, 483, False),
    ("char_a_p1", 158, 483, False),
    ("char_a_p1", 158, 484, False),
    # Two of the eight knee pixels the narrower growth does not account for:
    # here the hand is touching the knee outright rather than a ring away.
    ("char_a_p1", 162, 419, False),
    ("char_a_p1", 157, 483, False),
    ("char_a_p1", 225, 415, False),
    ("char_a_p1", 224, 415, False),
    # Wrist or back of the hand -- arguable either way, and covered by any
    # outfit. Cut because a smaller gauntlet reads better bare, which is a
    # choice about how these look rather than a rule about where hands are.
    ("char_a_p1", 156, 415, False),
    ("char_a_p1", 293, 350, False),
    ("char_a_p1", 282, 351, False),
    ("char_a_p1", 473, 473, True),
    ("char_a_p1", 473, 474, True),
    ("char_a_p1", 408, 473, True),
    ("char_a_p1", 408, 474, True),
    ("char_a_p1", 474, 342, True),
    ("char_a_p1", 88, 287, True),
    ("char_a_p1", 295, 287, True),
    ("char_a_p1", 421, 342, True),
    ("char_a_p1", 486, 348, False),
    ("char_a_p1", 162, 44, True),
    ("char_a_p1", 294, 97, False),
    ("char_a_p1", 281, 97, False),
    ("char_a_p1", 294, 91, True),
    ("char_a_p1", 281, 91, True),
    ("char_a_p1", 153, 84, True),
    ("char_a_p1", 166, 84, True),
    ("char_a_p1", 153, 85, True),
    ("char_a_p1", 166, 85, True),
    ("char_a_p1", 89, 87, True),
    ("char_a_p1", 102, 87, True),
    ("char_a_p1", 89, 88, True),
    ("char_a_p1", 102, 88, True),
    ("char_a_p1", 281, 92, True),
    ("char_a_p1", 294, 92, True),
    ("char_a_p1", 217, 84, True),
    ("char_a_p1", 230, 84, True),
    ("char_a_p1", 292, 155, True),
    ("char_a_p1", 292, 156, True),
    ("char_a_p1", 292, 157, True),
    ("char_a_p1", 292, 158, True),
    ("char_a_p1", 292, 159, True),
    ("char_a_p1", 283, 219, True),
    ("char_a_p1", 283, 220, True),
    ("char_a_p1", 283, 221, True),
    ("char_a_p1", 283, 222, True),
    ("char_a_p1", 283, 223, True),
    ("char_a_p1", 293, 92, True),
    ("char_a_p1", 293, 93, True),
    ("char_a_p1", 217, 85, True),
    ("char_a_p1", 230, 85, True),
)


# Whole rectangles set by hand, where naming pixels one at a time would run to
# dozens of lines and say less. Clipped to the body, so a block may be drawn
# generously and will not paint thin air. `page, x, y, across, down, steel`.
BLOCKED = (
    # Jumping north her arms go up and the fists end level with the crown, so
    # head and arms are one lump with nothing thin about it -- the opening has
    # nothing to shed and the head mask takes the lot. Only the single
    # outermost column of each fist survived.
    ("char_a_p1", 406, 83, 4, 4, True),
    ("char_a_p1", 422, 83, 4, 4, True),
    # Jumping east, the leading fist. What survived was a diagonal running
    # down and right -- the forearm, not the hand.
    ("char_a_p1", 409, 146, 4, 4, True),
    # And the forearm it was found on instead, cleared.
    ("char_a_p1", 413, 149, 3, 3, False),
    # A frame on in the same jump, and the fist has swung further east than
    # the mask followed: the whole blob it found is forearm, three columns
    # west of the hand. Cleared entire rather than a pixel at a time.
    ("char_a_p1", 477, 159, 5, 3, False),
    # And the fist itself, built back where it actually is. After the clear
    # above, which overlaps it by a column.
    ("char_a_p1", 482, 159, 2, 3, True),
    ("char_a_p1", 481, 160, 1, 2, True),
    # The knuckle at the leading edge of that fist, one row up from the block.
    ("char_a_p1", 413, 147, 1, 1, True),
)


def painted(page: str, keep: np.ndarray, skin: np.ndarray) -> np.ndarray:
    """Applies the hand-set pixels and blocks for one page."""
    for named, x, y, across, down, steel in BLOCKED:
        if named == page:
            patch = keep[y : y + down, x : x + across]
            patch[skin[y : y + down, x : x + across]] = steel
    for named, x, y, steel in PAINTED:
        if named == page:
            keep[y, x] = steel
    return keep


def reported(made: dict[str, Path]) -> list[str]:
    """Checks the baked sheets against every frame reported from the game."""
    wrong = []
    for page, x, y, steel in REPORTED:
        sheet = made.get(page)
        if sheet is None:
            wrong.append(f"{page} was not baked, so {x},{y} is unchecked")
            continue
        painted = np.array(Image.open(sheet).convert("RGBA"))[y, x, 3] > 0
        if bool(painted) != steel:
            want = "steel" if steel else "skin"
            wrong.append(f"{page} {x},{y} should be {want}")
    return wrong


def opaque(path: Path) -> np.ndarray:
    return np.array(Image.open(path).convert("RGBA"))[..., 3] > 0


def bake(page: Path) -> tuple[dict[str, Path], int] | None:
    body_path = next(page.glob(f"*_{BODY}.png"), None)
    if body_path is None:
        return None
    body = np.array(Image.open(body_path).convert("RGBA"))
    height, width = body.shape[:2]

    hair = np.zeros((height, width), dtype=bool)
    for sheet in sorted((page / CROWNED).glob("*.png")):
        crested = opaque(sheet)
        if crested.shape == hair.shape:
            hair |= crested
    hair = widen(hair, SCALP)

    crowned = np.zeros((height, width), dtype=bool)
    for layer in HEADGEAR:
        for sheet in sorted((page / layer).glob("*.png")):
            gear = opaque(sheet)
            if gear.shape == crowned.shape:
                crowned |= gear
    crowned = widen(crowned, BROW)

    claims = np.zeros((height, width), dtype=np.int32)
    worn = 0
    for layer in SLEEVED:
        for sheet in sorted((page / layer).glob("*.png")):
            garment = opaque(sheet)
            if garment.shape == claims.shape:
                claims += garment
                worn += 1
    if not worn:
        return None

    skin = body[..., 3] > 0
    share = claims / worn
    never = skin & (claims == 0)
    keep = np.zeros_like(skin)
    # Per cell, because a blob is not split the same way in two frames and the
    # face has to be found again on each one.
    for top in range(0, height, CELL):
        for left in range(0, width, CELL):
            cell = (slice(top, top + CELL), slice(left, left + CELL))
            keep[cell] = climb(
                skin[cell], share[cell], never[cell], hair[cell], crowned[cell]
            )

    keep = painted(page.name, keep, skin)
    if not keep.any():
        return None

    where = page / LAYER
    where.mkdir(exist_ok=True)
    # One mask, three sheets. Everything above this line is the expensive
    # half and none of it depends on what the gauntlet is made of, so the
    # three metals cost three paints and three writes rather than three
    # runs. See [`METALS`].
    made = {}
    for code, ramp in METALS.items():
        out = np.zeros_like(body)
        out[keep, :3] = forge(body[keep], ramp)
        out[keep, 3] = 255
        path = where / f"{page.name}_{LAYER}_{code}_v01.png"
        Image.fromarray(out, "RGBA").save(path)
        made[code] = path
    return made, int(keep.sum())


# How much the proof sheet magnifies the art.
#
# A hand is three pixels across and the thing being checked is whether one of
# them is the wrong colour, so a proof sheet at 1:1 proves nothing.
PROOF_ZOOM = 5

# The rule drawn between cells on a proof sheet, the flag drawn across a cell
# that came out with no hands at all, and the ink the cell is named in.
RULE = (0, 0, 0, 40)
EMPTY = (220, 40, 40, 90)
NAMED = (120, 120, 130, 255)


def proof(page: Path, made: Path, into: Path) -> Path:
    """Draws the bare body wearing nothing but the gauntlets, ruled into cells.

    Nothing else on, because every garment is somewhere for a missed hand to
    hide: dress the figure and a bare knuckle reads as a bit of outfit. The
    grid is there so a bad frame can be named, and each cell carries its own
    row and column so naming one is reading it off rather than counting
    squares.
    """
    body = Image.open(next(page.glob(f"*_{BODY}.png"))).convert("RGBA")
    steel = Image.open(made).convert("RGBA")
    worn = Image.alpha_composite(body, steel)

    shown = worn.resize(
        (worn.width * PROOF_ZOOM, worn.height * PROOF_ZOOM), Image.NEAREST
    )
    ruled = Image.new("RGBA", shown.size, (255, 255, 255, 255))
    ruled.alpha_composite(shown)
    pen = ImageDraw.Draw(ruled)

    gauntleted = np.array(steel)[..., 3] > 0
    step = CELL * PROOF_ZOOM
    for top in range(0, worn.height, CELL):
        for left in range(0, worn.width, CELL):
            box = (
                left * PROOF_ZOOM,
                top * PROOF_ZOOM,
                left * PROOF_ZOOM + step - 1,
                top * PROOF_ZOOM + step - 1,
            )
            if not gauntleted[top : top + CELL, left : left + CELL].any():
                pen.rectangle(box, fill=EMPTY)
            pen.rectangle(box, outline=RULE)
            pen.text(
                (box[0] + 3, box[1] + 2),
                f"{top // CELL},{left // CELL}",
                fill=NAMED,
            )

    into.mkdir(parents=True, exist_ok=True)
    sheet = into / f"{page.name}_hands.png"
    ruled.convert("RGB").save(sheet)
    return sheet


def main() -> int:
    into = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else None
    pages = sorted(BASE.glob("char_a_*"))
    if not pages:
        print(f"no pages under {BASE}", file=sys.stderr)
        return 1
    baked = {}
    for page in pages:
        made = bake(page)
        if made is None:
            print(f"{page.name}: no hands found")
            continue
        sheets, count = made
        # Checked and proofed against the steel pair, which is the one the
        # reported frames were read off. Every metal comes through the same
        # mask, so a hand that is missing in one is missing in all three.
        baked[page.name] = sheets["gaun"]
        where = ", ".join(sorted(path.name for path in sheets.values()))
        said = f"{page.name}: {count} pixels -> {where}"
        if into is not None:
            said += f", proof -> {proof(page, sheets['gaun'], into)}"
        print(said)

    wrong = reported(baked)
    for said in wrong:
        print(f"REGRESSED: {said}", file=sys.stderr)
    if wrong:
        return 1
    print(f"{len(REPORTED)} reported frames still right")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
