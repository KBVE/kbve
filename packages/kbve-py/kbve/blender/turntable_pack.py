"""Pixel a turntable's renders and pack them for a game.

    kbve-turntable-pack frames/ out/ --name airship --atlas wings.png \\
        --colors 16 --columns 6 --poses up level down

Reads frames/hull/NN.png and frames/<pose>/NN.png, quantizes all of them to one
shared palette, cuts alpha hard and rings each silhouette with one pixel of
ink. Writes <name>.png (the hull, a grid of whole cells), and the wings as
<name>_wings.png with <name>.wings: each facing's wings cropped to one window
that holds every pose, packed.
"""

import argparse
import glob
import json
import os

from PIL import Image

INK = (28, 18, 26, 255)
SHEET_MAX = 4096
NEIGHBOURS = ((1, 0), (-1, 0), (0, 1), (0, -1))


def parse_args(argv=None):
    p = argparse.ArgumentParser(prog="kbve-turntable-pack")
    p.add_argument("frames")
    p.add_argument("out")
    p.add_argument("--name", required=True)
    p.add_argument("--atlas", default=None, help="wings sheet filename (default: <name>_wings.png)")
    p.add_argument("--colors", type=int, default=16)
    p.add_argument("--columns", type=int, default=6)
    p.add_argument("--poses", nargs="+", default=["up", "level", "down"])
    return p.parse_args(argv)


def load(frames, layer):
    paths = sorted(glob.glob(os.path.join(frames, layer, "*.png")))
    return [Image.open(p).convert("RGBA") for p in paths]


def hard_alpha(frame):
    return frame.getchannel("A").point(lambda a: 255 if a >= 128 else 0)


def shared_palette(frames, colors):
    cell = frames[0].width
    strip = Image.new("RGB", (cell * len(frames), cell))
    for i, frame in enumerate(frames):
        strip.paste(frame.convert("RGB"), (i * cell, 0), mask=hard_alpha(frame))
    # One over, for the black the strip shows where nothing was pasted.
    return strip.quantize(
        colors=colors + 1, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)


def pixel(frame, palette, under=None):
    """Quantized, hard-edged and inked. `under` is a layer this one is drawn
    over: no ink goes on its pixels, so a wing's ring never draws a line across
    the hull it sits in front of."""
    solid = hard_alpha(frame)
    flat = frame.convert("RGB").quantize(palette=palette, dither=Image.Dither.NONE)
    flat = flat.convert("RGB").load()
    held = solid.load()
    beneath = under.load() if under is not None else None
    out = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    px = out.load()
    w, h = frame.size
    for y in range(h):
        for x in range(w):
            if held[x, y]:
                px[x, y] = flat[x, y] + (255,)
            elif (beneath is None or beneath[x, y][3] == 0) and any(
                0 <= x + dx < w and 0 <= y + dy < h and held[x + dx, y + dy]
                for dx, dy in NEIGHBOURS
            ):
                px[x, y] = INK
    return out


def grid(cells, columns):
    cell = cells[0].width
    rows = -(-len(cells) // columns)
    sheet = Image.new("RGBA", (cell * columns, cell * rows), (0, 0, 0, 0))
    for i, frame in enumerate(cells):
        sheet.paste(frame, ((i % columns) * cell, (i // columns) * cell))
    return sheet


def window(posed):
    boxes = [b for b in (p.getbbox() for p in posed) if b]
    if not boxes:
        return (0, 0, 1, 1)
    return (
        min(b[0] for b in boxes),
        min(b[1] for b in boxes),
        max(b[2] for b in boxes),
        max(b[3] for b in boxes),
    )


def shelves(sizes):
    """Place (w, h) rectangles on shelves, tallest first. Returns each one's
    top-left by index, and the sheet size that holds them."""
    order = sorted(range(len(sizes)), key=lambda i: -sizes[i][1])
    placed, x, y, shelf, width = {}, 0, 0, 0, 0
    for i in order:
        w, h = sizes[i]
        if x + w > SHEET_MAX:
            x, y, shelf = 0, y + shelf, 0
        placed[i] = (x, y)
        x += w
        shelf = max(shelf, h)
        width = max(width, x)
    height = y + shelf
    if height > SHEET_MAX:
        raise SystemExit(f"wings need {width}x{height}, over {SHEET_MAX}")
    return placed, (width, height)


def pack(frames, out, name, atlas=None, colors=16, columns=6, poses=("up", "level", "down")):
    poses = list(poses)
    hull = load(frames, "hull")
    if not hull:
        raise SystemExit(f"no frames in {os.path.join(frames, 'hull')}")
    wings = {pose: load(frames, pose) for pose in poses}
    facings = len(hull)
    for pose, layer in wings.items():
        if len(layer) != facings:
            raise SystemExit(f"{pose} has {len(layer)} frames, hull has {facings}")
    os.makedirs(out, exist_ok=True)

    palette = shared_palette(hull + [f for pose in poses for f in wings[pose]], colors)
    hulls = [pixel(f, palette) for f in hull]
    sheet = grid(hulls, columns)
    sheet.save(os.path.join(out, f"{name}.png"))

    windows, crops = [], []
    for i in range(facings):
        posed = [pixel(wings[pose][i], palette, hulls[i]) for pose in poses]
        box = window(posed)
        windows.append(box)
        crops.append([p.crop(box) for p in posed])

    keys = [(i, k) for i in range(facings) for k in range(len(poses))]
    sizes = [(windows[i][2] - windows[i][0], windows[i][3] - windows[i][1]) for i, _ in keys]
    placed, size = shelves(sizes)
    sheet_of_wings = Image.new("RGBA", size, (0, 0, 0, 0))
    for n, (i, k) in enumerate(keys):
        sheet_of_wings.paste(crops[i][k], placed[n])
    sheet_of_wings.save(os.path.join(out, atlas or f"{name}_wings.png"))

    at = {key: list(placed[n]) for n, key in enumerate(keys)}
    with open(os.path.join(out, f"{name}.wings"), "w") as f:
        json.dump(
            {
                "cell": hull[0].width,
                "poses": poses,
                "facings": [
                    {
                        "window": [
                            windows[i][0],
                            windows[i][1],
                            windows[i][2] - windows[i][0],
                            windows[i][3] - windows[i][1],
                        ],
                        "at": [at[(i, k)] for k in range(len(poses))],
                    }
                    for i in range(facings)
                ],
            },
            f,
            indent=1,
        )
    return sheet.size, size


COMPASS = (
    "south", "south-south-west", "south-west", "west-south-west",
    "west", "west-north-west", "north-west", "north-north-west",
    "north", "north-north-east", "north-east", "east-north-east",
    "east", "east-south-east", "south-east", "south-south-east",
)


def compass_names(facings):
    """The npcdb names of ``facings`` points turned clockwise from south, as
    the turntable renders them."""
    if 16 % facings:
        raise SystemExit(f"{facings} facings is not a turn of the sixteen-point compass")
    return list(COMPASS[::16 // facings])


def clips(frames, out, names=None, colors=24, sheet=None, per_facing=False, wrap=None,
          own_windows=False, aim_frame=0):
    """A creature's clips, one sheet each: a row a facing, a column a frame,
    every cell cut to one window that holds every frame of every clip.

    ``frames`` holds a directory a clip, each of NN_KK.png (facing, frame)
    and the meta.json the turntable wrote. With ``sheet``, the clips are
    stacked into that one file instead, each starting on the row the layout
    gives it. With ``per_facing``, each facing of each clip is a sheet of its
    own, <clip>/<facing>.png, so a big body stays under a GPU's size limit;
    ``wrap`` then caps a sheet's columns and runs the frames on into the next
    row. With ``own_windows`` as well, each clip is cut to a window of its
    own, and says its own cell size, ground row and foot column; a clip
    rendered with a --mark says where it aims from at each facing, read off
    frame ``aim_frame``, and may face fewer ways than the others. Returns the
    layout it saved as sprite.json."""
    if sheet and per_facing:
        raise SystemExit("--sheet stacks every clip into one file; --per-facing splits them")
    if own_windows and not per_facing:
        raise SystemExit("--own-windows cuts each clip to itself, which needs --per-facing")
    names = names or sorted(d.name for d in os.scandir(frames) if d.is_dir())
    if not names:
        raise SystemExit(f"no clip directories in {frames}")
    shot = {}
    metas = {}
    ground = None
    for name in names:
        with open(os.path.join(frames, name, "meta.json")) as f:
            meta = json.load(f)
        if ground is not None and meta["ground_row"] != ground:
            raise SystemExit(f"{name} was framed apart from the others; render every clip with one --fit")
        ground = meta["ground_row"]
        metas[name] = meta
        grid_of = {}
        for path in sorted(glob.glob(os.path.join(frames, name, "*_*.png"))):
            facing, frame = os.path.basename(path)[:-4].split("_")
            grid_of[(int(facing), int(frame))] = Image.open(path).convert("RGBA")
        facings = 1 + max(i for i, _ in grid_of)
        count = 1 + max(k for _, k in grid_of)
        if len(grid_of) != facings * count:
            raise SystemExit(f"{name} is missing frames: {len(grid_of)} of {facings}x{count}")
        shot[name] = (facings, count, grid_of)

    facings_of = {f for f, _, _ in shot.values()}
    if len(facings_of) != 1 and not own_windows:
        raise SystemExit(f"clips disagree on facings: {sorted(facings_of)}")

    every = [im for _, _, g in shot.values() for im in g.values()]
    palette = shared_palette(every, colors)
    inked = {name: (f, c, {key: pixel(im, palette) for key, im in g.items()})
             for name, (f, c, g) in shot.items()}
    box = window([im for _, _, g in inked.values() for im in g.values()])
    w, h = box[2] - box[0], box[3] - box[1]

    os.makedirs(out, exist_ok=True)
    layout = {
        "frame_width": w,
        "frame_height": h,
        "ground_row": round(ground - box[1], 2),
        "facings": max(facings_of),
        "clips": {},
    }
    if per_facing:
        windows = {name: window(list(g.values())) for name, (_, _, g) in inked.items()} if own_windows else {}
        return _per_facing(inked, box, out, layout, wrap, windows, ground, metas, aim_frame)
    columns = max(count for _, count, _ in inked.values())
    facings = layout["facings"]
    shared = Image.new("RGBA", (w * columns, h * facings * len(inked)), (0, 0, 0, 0)) if sheet else None
    for n, (name, (_, count, g)) in enumerate(inked.items()):
        top = n * facings if sheet else 0
        own = shared if sheet else Image.new("RGBA", (w * count, h * facings), (0, 0, 0, 0))
        for (i, k), im in g.items():
            own.paste(im.crop(box), (k * w, (top + i) * h))
        if not sheet:
            own.save(os.path.join(out, f"{name}.png"))
        layout["clips"][name] = {"frames": count, "row": top}
    if sheet:
        shared.save(os.path.join(out, sheet))
        layout["sheet"] = sheet
        layout["columns"] = columns
        layout["rows"] = facings * len(inked)
    with open(os.path.join(out, "sprite.json"), "w") as f:
        json.dump(layout, f, indent=1)
    return layout


def _per_facing(inked, box, out, layout, wrap, windows, ground, metas, aim_frame):
    columns = wrap or max(count for _, count, _ in inked.values())
    layout["columns"] = columns
    for name, (facings, count, g) in inked.items():
        cut = windows.get(name, box)
        w, h = cut[2] - cut[0], cut[3] - cut[1]
        named = compass_names(facings)
        across = min(columns, count)
        down = -(-count // across)
        os.makedirs(os.path.join(out, name), exist_ok=True)
        files = {}
        for i in range(facings):
            own = Image.new("RGBA", (w * across, h * down), (0, 0, 0, 0))
            for k in range(count):
                own.paste(g[(i, k)].crop(cut), ((k % across) * w, (k // across) * h))
            path = f"{name}/{named[i]}.png"
            own.save(os.path.join(out, path))
            files[named[i]] = path
        clip = {"frames": count, "row": 0, "columns": across, "files": files}
        if windows:
            size = metas[name]["size"]
            clip.update({
                "frame_width": w,
                "frame_height": h,
                "ground_row": round(ground - cut[1], 2),
                "foot_column": round(size / 2 - cut[0], 2),
            })
            marks = metas[name].get("marks")
            if marks:
                clip["aims"] = {
                    named[i]: [round(marks[f"{i:02d}_{aim_frame:02d}"][0] - cut[0], 2),
                               round(marks[f"{i:02d}_{aim_frame:02d}"][1] - cut[1], 2)]
                    for i in range(facings)
                }
        layout["clips"][name] = clip
    with open(os.path.join(out, "sprite.json"), "w") as f:
        json.dump(layout, f, indent=1)
    return layout


def clips_main(argv=None):
    p = argparse.ArgumentParser(prog="kbve-turntable-clips")
    p.add_argument("frames", help="a directory a clip, as the turntable wrote them")
    p.add_argument("out")
    p.add_argument("--clips", nargs="+", default=None, help="which, in order (default: all)")
    p.add_argument("--colors", type=int, default=24)
    p.add_argument("--sheet", default=None, help="stack every clip into this one file")
    p.add_argument("--per-facing", action="store_true", help="a sheet a facing of each clip")
    p.add_argument("--wrap", type=int, default=None, help="with --per-facing, columns a sheet at most")
    p.add_argument("--own-windows", action="store_true", help="with --per-facing, each clip cut to itself")
    p.add_argument("--aim-frame", type=int, default=0, help="frame a marked clip's aims are read off")
    a = p.parse_args(argv)
    layout = clips(a.frames, a.out, a.clips, a.colors, a.sheet, a.per_facing, a.wrap,
                   a.own_windows, a.aim_frame)
    print(f"{layout['frame_width']}x{layout['frame_height']} cells, ground at {layout['ground_row']}:",
          ", ".join(f"{k} {v['frames']} from row {v['row']}" for k, v in layout["clips"].items()))


def main(argv=None):
    a = parse_args(argv)
    hull, wings = pack(a.frames, a.out, a.name, a.atlas, a.colors, a.columns, a.poses)
    print("hull", hull, "wings", wings)


if __name__ == "__main__":
    main()
