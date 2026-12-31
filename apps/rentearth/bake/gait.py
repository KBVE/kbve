"""How fast a sequence played in place walks, from its feet: the bake's
measure of a gait whose source carries no travel, and the audit's check of it."""
import numpy

# Each limit was set against the 91 gaits whose source carries their travel:
# the speed found is within 8% of it, 4.5% in nine of ten.
# A planted foot's velocity changes by less than this part of itself, and this many m/s, a frame.
STEADY, STEADY_FLOOR = 0.4, 0.1
# Metres a second under which feet are shifting, not going: the slowest gait, a crawl, goes 0.6.
GOING = 0.5
# Of the ground the planted feet cover, how much must be the one way.
STRAIGHT = 0.8
# Of the sequence that each foot must be planted.
EACH = 0.02
# Of the ground a foot swings over, how much it must cover each time it is planted: 0.12 at least in a gait.
STRIDE = 0.1
# Metres off one straight slope that the planted feet lie, and under it that any foot goes:
# 0.046 and 0.08 at most in a gait, 0.052 and 0.11 in a fall's kicking.
ON_GROUND, UNDER = 0.048, 0.1
# Past these, feet that push back are a turn, a side step or a strike and not a gait on the spot: the part of
# the sequence both feet stand, the ground they push forward of what they push back, and the degrees the hips
# turn. 0.02, 0.34 and 5 at most in 69 gaits.
STANDS, RETURNS, TURNS = 0.1, 0.6, 15.0
# Metres over where a fall's root ends that it has come down.
DOWN = 0.03


def came_down(heights):
    """The frame a landing's root, at these heights, has come down by: 0 if only in its last two."""
    down = next(n for n, height in enumerate(heights) if height <= heights[-1] + DOWN)
    return down if down < len(heights) - 2 else 0


def on_the_spot(left, right, hips, at):
    """Metres a second a sequence whose root stays where it is walks, None if it is no gait. `hips` is the
    (x, y) from the right thigh to the left a frame."""
    walked = feet(left, right, at)
    ways = numpy.unwrap([numpy.arctan2(y, x) for x, y in hips])
    turned = abs(float(numpy.degrees(ways[-1] - ways[0])))
    if not walked["gait"] or walked["stands"] > STANDS or walked["returns"] > RETURNS or turned > TURNS:
        return None
    return walked["speed"]


def feet(left, right, at):
    """The ground a figure's planted feet push back: metres a second, the way
    it goes, and whether it is a gait at all. From each foot's (x, y, height)
    a frame and the frames' times. A foot is planted while it is the lower
    and goes back steadily; its height says nothing on a slope."""
    np = numpy
    left, right, at = (np.asarray(v, dtype=float) for v in (left, right, at))
    none = {"speed": 0.0, "way": [0.0, 0.0], "gait": False}
    if len(at) < 4:
        return none
    whole = float(at[-1] - at[0])
    dt = np.maximum(np.diff(at), 1e-6)
    velocity = [np.diff(foot, axis=0) / dt[:, None] for foot in (left, right)]
    lower = [left[1:, 2] <= right[1:, 2], right[1:, 2] < left[1:, 2]]
    rough = -sum((v[low, :2] * dt[low, None]).sum(axis=0) for v, low in zip(velocity, lower))
    if np.linalg.norm(rough) < 1e-6:
        return none
    way = rough / np.linalg.norm(rough)
    went, covered, returned, shares, strides, ground = np.zeros(2), 0.0, 0.0, [], [], []
    for foot, v, low in zip((left, right), velocity, lower):
        jolt = np.linalg.norm(np.diff(v, axis=0), axis=1)
        change = np.zeros(len(v))
        change[1:] = jolt
        change[:-1] = np.maximum(change[:-1], jolt)
        steady = low & (change < STEADY * np.linalg.norm(v, axis=1) + STEADY_FLOOR)
        ahead = v[:, :2] @ way
        planted = steady & (ahead < 0)
        returned += float(np.maximum(ahead * dt, 0.0)[steady].sum())
        along = foot[:, :2] @ way
        times = int(planted[0]) + int(np.count_nonzero(planted[1:] & ~planted[:-1]))
        pushed = float((-(v[planted, :2] @ way) * dt[planted]).sum())
        shares.append(float(dt[planted].sum()))
        strides.append(pushed / max(times, 1) / max(float(along.max() - along.min()), 1e-9))
        went += (v[planted, :2] * dt[planted, None]).sum(axis=0)
        covered += float((np.linalg.norm(v[planted, :2], axis=1) * dt[planted]).sum())
        ground.append(np.stack([along[1:][planted], foot[1:][planted, 2]], axis=1))
    time, ground = sum(shares), np.concatenate(ground)
    if time <= 0.0 or len(ground) < 3 or np.linalg.norm(went) < 1e-9:
        return none
    speed = float(np.linalg.norm(went)) / time
    slope = np.polyfit(ground[:, 0], ground[:, 1], 1)
    off = float(np.sqrt(np.mean((ground[:, 1] - np.polyval(slope, ground[:, 0])) ** 2)))
    under = -min(float((foot[:, 2] - np.polyval(slope, foot[:, :2] @ way)).min()) for foot in (left, right))
    standing = np.max([np.linalg.norm(v[:, :2], axis=1) for v in velocity], axis=0) < 0.1 * speed
    found = {
        "speed": speed,
        "stands": float(dt[standing].sum()) / whole,
        "returns": returned / max(covered, 1e-9),
        "way": [float(v) for v in -went / np.linalg.norm(went)],
        "straight": float(np.linalg.norm(went)) / max(covered, 1e-9),
        "each": min(shares) / whole,
        "planted": time / whole,
        "stride": min(strides),
        "off_ground": off,
        "under": under,
    }
    found["gait"] = bool(
        speed >= GOING
        and found["straight"] >= STRAIGHT
        and found["each"] >= EACH
        and found["stride"] >= STRIDE
        and off <= ON_GROUND
        and under <= UNDER
    )
    return found
