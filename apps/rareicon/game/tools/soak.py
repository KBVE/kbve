"""Where a soak's slow frames went, from the hitch log `soak.sh` wrote.

Usage: python3 soak.py HITCH_LOG [LOAD_TXT]

A frame is a stall here past STALL ms: a 60Hz screen holds every frame to
16.7ms by the drawable, so the hitch log's own budget names nearly all of them.
The schedules and the waits are left out of the blame; they hold everything.
"""

import collections
import re
import sys

STALL = 25.0
WAITED = 0.25
BUCKETS = (25.0, 50.0, 100.0)
WORST = 15
BLAMED = 20
HOLDERS = (
    "run_main",
    "run_render_schedule",
    "run_fixed_main",
    "FixedMain",
    "prepare_windows",
)


def systems(line):
    for part in line.split("|", 1)[1].split(";"):
        part = part.strip()
        if not part:
            continue
        name, ms = part.rsplit(" ", 1)
        if any(holder in name for holder in HOLDERS):
            continue
        yield name, float(ms)


def main():
    windows, played_windows, frames, waited, covered = [], [], [], [], []
    for line in open(sys.argv[1], errors="replace"):
        if line.startswith("hitch:"):
            windows.append(line.split("|")[:4])
        elif line.startswith("frames:"):
            played_windows.append(line.strip())
        elif line.startswith("over:"):
            ms = float(re.match(r"over: ([\d.]+)ms", line).group(1))
            frames.append((ms, list(systems(line))))
            covered.append(" covered |" in line.split("|", 1)[0] + "|")
            # Systems' own time in it; a frame mostly not spent in them
            # waited -- on the GPU, the display, or a machine running others.
            named = sum(spent for _, spent in frames[-1][1])
            waited.append(ms > STALL and named < ms * WAITED)

    if len(sys.argv) > 2:
        print("load before and after:")
        for line in open(sys.argv[2]):
            print("  " + line.strip().split("load averages:")[-1].strip())

    print("\nwindows:")
    for window in windows:
        print("  " + " |".join(window).strip())
    for window in played_windows:
        print("  " + window)

    print("\nstalls:", ", ".join(
        f">{b:.0f}ms {sum(1 for ms, _ in frames if ms > b)}" for b in BUCKETS
    ))
    print(f"  of those over {STALL:.0f}ms, {sum(waited)} spent under a quarter of"
          " themselves in any system: waits, not work")

    # The cover hides what is paid under it; what lands after is a hitch.
    played = [ms for (ms, _), under in zip(frames, covered) if not under]
    print(f"  in play: {sum(1 for ms in played if ms > STALL)} over {STALL:.0f}ms,"
          f" worst {max(played, default=0.0):.1f}ms;"
          f" under the cover: {sum(covered)}")

    print(f"\nworst {WORST}:")
    ranked = sorted(zip(frames, covered), key=lambda f: -f[0][0])[:WORST]
    for (ms, named), under in ranked:
        dearest = "; ".join(f"{n.split('::')[-1][:40]} {v:.0f}" for n, v in named[:4])
        mark = "wait" if sum(v for _, v in named) < ms * WAITED else "work"
        print(f"  {ms:7.1f}ms {mark}{' covered' if under else ''}  {dearest}")

    count, most, total = collections.Counter(), collections.Counter(), collections.Counter()
    for ms, named in frames:
        if ms <= STALL:
            continue
        for name, spent in named:
            count[name] += 1
            most[name] = max(most[name], spent)
            total[name] += spent
    print(f"\nmost blamed in frames over {STALL:.0f}ms:")
    for name, spent in total.most_common(BLAMED):
        print(f"  x{count[name]:3d} max {most[name]:6.1f} total {spent:7.1f}  {name[:100]}")


main()
