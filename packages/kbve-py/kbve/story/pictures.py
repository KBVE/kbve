"""Drawn pictures made into whatever shows them. Blender's PNG is the master,
and every other format is made from it: plain Python on Pillow, no Blender.

    kbve-pictures convert <png or folder>... --to webp,ktx2 [--out dir] [--whole]
    kbve-pictures weigh <png or folder>...    what each format costs
    kbve-pictures check <png or folder>...    that each has a clear ground

png, webp and avif are small to fetch and are raw pixels once loaded; ktx2 is
Basis UASTC, which stays compressed in the GPU at a byte a pixel. Each picture
is cut to what is drawn unless --whole is given, with where it was cut from in
crops.json beside it.
"""
import argparse
import glob
import json
import os
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

from PIL import Image, ImageChops

BASISU = os.environ.get("BASISU", "basisu")
FORMATS = ("png", "webp", "avif", "ktx2")
# What a pixel takes in the GPU.
LOADED = {"png": 4, "webp": 4, "avif": 4, "ktx2": 1}
# A compressed texture is whole blocks of this many pixels.
BLOCK = 4
# Clear pixels kept round a cut picture, for its edge to fade into.
MARGIN = 2


class Filled(Exception):
    pass


def clear(image, named):
    """The picture as RGBA, if it was drawn on a clear ground: a bust runs off
    the bottom and the sides, so only its top corners have to be clear."""
    if "A" not in image.getbands() and "transparency" not in image.info:
        raise Filled(f"{named}: no alpha")
    image = image.convert("RGBA")
    alpha = image.getchannel("A")
    corners = [alpha.getpixel((x, 0)) for x in (0, image.width - 1)]
    if any(corners):
        raise Filled(f"{named}: filled to its top corners (alpha {corners})")
    if alpha.getbbox() is None:
        raise Filled(f"{named}: nothing drawn")
    return image


def read(path):
    with Image.open(path) as image:
        return clear(image, path)


def cut_off(image):
    """Which edges the drawing runs into, the bottom aside."""
    alpha = image.getchannel("A")
    w, h = image.size
    edges = {"top": (0, 0, w, 1), "left": (0, 0, 1, h), "right": (w - 1, 0, w, h)}
    return [side for side, strip in edges.items() if alpha.crop(strip).getextrema()[1] > 128]


def box(image):
    """Where the drawing is, (left, top, width, height), out to whole blocks."""
    left, top, right, bottom = image.getchannel("A").getbbox()
    left, top = (max(0, v - MARGIN) // BLOCK * BLOCK for v in (left, top))
    ends = ((right, image.width), (bottom, image.height))
    right, bottom = (-(-(min(v + MARGIN, most)) // BLOCK) * BLOCK for v, most in ends)
    return left, top, right - left, bottom - top


def cut(image, at):
    left, top, w, h = at
    return image.crop((left, top, left + w, top + h))


def basis(source, out):
    done = subprocess.run(
        [BASISU, "-ktx2", "-uastc", "-uastc_level", "3", "-srgb",
         "-output_file", os.path.abspath(out), os.path.abspath(source)],
        capture_output=True,
        text=True,
    )
    if done.returncode != 0 or not os.path.isfile(out):
        raise RuntimeError(f"basisu failed on {source}: {done.stdout[-400:]} {done.stderr[-400:]}")


def write(image, path):
    """A picture in the format its path names."""
    kind = os.path.splitext(path)[1][1:]
    if kind == "png":
        image.save(path, optimize=True)
    elif kind == "webp":
        image.save(path, quality=90, alpha_quality=100, method=6)
    elif kind == "avif":
        image.save(path, quality=80, speed=4)
    elif kind == "ktx2":
        with tempfile.TemporaryDirectory() as tmp:
            # Blocks are whole, so a picture that is not is filled out clear.
            whole = tuple(-(-v // BLOCK) * BLOCK for v in image.size)
            source = os.path.join(tmp, "source.png")
            image.crop((0, 0, *whole)).save(source)
            basis(source, path)
    else:
        raise ValueError(f"{path}: not one of {', '.join(FORMATS)}")


def unpacked(path):
    """What a written picture looks like once loaded."""
    if not path.endswith(".ktx2"):
        with Image.open(path) as image:
            return image.convert("RGBA")
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run([BASISU, "-unpack", os.path.abspath(path)], cwd=tmp, capture_output=True, check=True)
        # As BC7: every PC has it, and ASTC, which Apple has, loses less.
        made = glob.glob(os.path.join(tmp, "*_unpacked_rgba_BC7*.png"))
        if not made:
            raise RuntimeError(f"basisu unpacked nothing from {path}")
        with Image.open(made[0]) as image:
            return image.convert("RGBA")


def loop(images, times, path, matte=None):
    """Pictures shown in turn, `times` milliseconds each. Video has no alpha
    and one rate, so an mp4 needs a matte to lie on and times all alike."""
    kind = os.path.splitext(path)[1][1:]
    if kind in ("webp", "png"):
        packed = {"quality": 90, "method": 4, "background": (0, 0, 0, 0)} if kind == "webp" else {}
        images[0].save(path, save_all=True, append_images=images[1:], duration=times, loop=0, **packed)
        return
    if kind != "mp4":
        raise ValueError(f"{path}: a loop is webp, png or mp4")
    if matte is None or len(set(times)) != 1:
        raise ValueError(f"{path}: an mp4 needs a matte and one time for every picture")
    with tempfile.TemporaryDirectory() as tmp:
        ground = Image.new("RGBA", images[0].size, matte)
        for n, image in enumerate(images):
            Image.alpha_composite(ground, image).convert("RGB").save(os.path.join(tmp, f"{n:04d}.png"))
        subprocess.run(
            ["ffmpeg", "-y", "-loglevel", "error", "-framerate", str(round(1000 / times[0])),
             "-i", os.path.join(tmp, "%04d.png"), "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
             "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", path],
            check=True,
        )


# A picture is kept as a patch of another when that is no more than this share
# of its size.
PATCH = 0.6


def differs(a, b):
    """The most any channel of each pixel is off."""
    bands = [ImageChops.difference(x, y) for x, y in zip(a.split(), b.split())]
    most = bands[0]
    for band in bands[1:]:
        most = ImageChops.lighter(most, band)
    return most


def patched(base, image):
    """Where `image` is not as `base` is, out to whole blocks and one past, so
    its edge is the same in both; None where it is the same throughout."""
    at = differs(base, image).point(lambda v: 255 if v > 2 else 0).getbbox()
    if at is None:
        return None
    left, top = (max(0, v - BLOCK) // BLOCK * BLOCK for v in at[:2])
    right, bottom = (-(-(v + BLOCK) // BLOCK) * BLOCK for v in at[2:])
    right, bottom = (min(v, -(-most // BLOCK) * BLOCK) for v, most in zip((right, bottom), image.size))
    return left, top, right - left, bottom - top


# How far off a pixel is before it is seen to move: under it are halftone dots
# that shift with the shading.
SEEN = 16


def moved(image, rest, other, within):
    """The picture with whatever is in `other` and not in `rest` in it, and the
    blocks that takes; None where nothing within is."""
    mask = Image.new("L", image.size)
    part = differs(rest.crop(within), other.crop(within)).point(lambda v: 255 if v > SEEN else 0)
    mask.paste(part, within[:2])
    made = image.copy()
    made.paste(other, (0, 0), mask)
    at = patched(image, made)
    return at and (at, made)


def kept(images, order):
    """How each picture is kept, {"box"} whole, {"box", "over"} as what stands
    in for part of another that is, or {"as"} another it is the same as."""
    how, whole = {}, []
    for name in dict.fromkeys(order):
        image = images[name]
        full = box(image)
        best = None
        for base in whole:
            at = patched(images[base], image)
            if at is None:
                best = (base, None)
                break
            small = at[2] * at[3] <= PATCH * full[2] * full[3]
            if small and (best is None or at[2] * at[3] < best[1][2] * best[1][3]):
                best = (base, at)
        if best is None:
            whole.append(name)
            how[name] = {"box": list(full)}
        elif best[1] is None:
            how[name] = {"as": best[0]}
        else:
            how[name] = {"box": list(best[1]), "over": best[0]}
    return how


def put(images, how, out, kind):
    """Writes what is kept of each picture; gives what they weigh."""
    jobs = [(cut(images[n], k["box"]), os.path.join(out, f"{n}.{kind}")) for n, k in how.items() if "box" in k]
    each(lambda job: write(*job), jobs)
    patches = sum("over" in k for k in how.values())
    loaded = sum(i.width * i.height for i, _ in jobs) * LOADED[kind]
    size = sum(os.path.getsize(p) for _, p in jobs)
    whole = len(jobs) - patches
    return f"{kind}: {whole} whole, {patches} patches, {size / 1e6:.2f} MB to fetch, {loaded / 1e6:.1f} MB loaded"


def reel(images, order, out, kind, fps):
    """A performance as it is played: what is kept of each different picture,
    and what order they go in."""
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    how = kept(images, order)
    weighed = put(images, how, out, kind)
    with open(os.path.join(out, "reel.json"), "w") as f:
        played = {"size": list(images[order[0]].size), "fps": fps, "format": kind, "pictures": how, "frames": order}
        json.dump(played, f, indent=1)
        f.write("\n")
    return weighed


def found(places):
    paths = []
    for place in places:
        paths += sorted(glob.glob(os.path.join(place, "*.png"))) if os.path.isdir(place) else [place]
    if not paths:
        sys.exit("pictures: no PNG there")
    return paths


def each(run, items):
    # A few at once: the encoders are threaded already.
    with ThreadPoolExecutor(4) as pool:
        return list(pool.map(run, items))


def check(args):
    bad = 0
    for path in found(args.pictures):
        try:
            image = read(path)
        except Filled as why:
            print(f"FILLED {why}")
            bad += 1
            continue
        if off := cut_off(image):
            print(f"cut off at the {', '.join(off)}: {path}")
    if bad:
        sys.exit(f"pictures: {bad} not on a clear ground")


def convert(args):
    kinds = args.to.split(",")
    if unknown := set(kinds) - set(FORMATS):
        sys.exit(f"pictures: {', '.join(sorted(unknown))} is not one of {', '.join(FORMATS)}")
    if "ktx2" in kinds and not shutil.which(BASISU):
        sys.exit("pictures: ktx2 needs basisu (brew install basis_universal)")
    paths = found(args.pictures)
    names = [os.path.splitext(os.path.basename(p))[0] for p in paths]
    if len(set(names)) != len(names):
        sys.exit("pictures: two pictures of one name would be written over each other")
    os.makedirs(args.out, exist_ok=True)
    try:
        images = [read(p) for p in paths]
    except Filled as why:
        sys.exit(f"pictures: {why}")
    boxes = [(0, 0, *i.size) if args.whole else box(i) for i in images]
    jobs = [(i, at, os.path.join(args.out, f"{n}.{kind}")) for i, at, n in zip(images, boxes, names) for kind in kinds]
    each(lambda job: write(cut(job[0], job[1]), job[2]), jobs)
    with open(os.path.join(args.out, "crops.json"), "w") as f:
        json.dump({n: {"size": list(i.size), "box": list(at)} for n, i, at in zip(names, images, boxes)}, f, indent=1)
    print(f"pictures: {len(jobs)} written to {args.out}")


def weigh(args):
    """Each format over all the pictures: to fetch, loaded, and how far what
    is seen is off what was drawn, laid on white and on black."""
    paths = found(args.pictures)
    images = [read(p) for p in paths]
    whole = sum(i.width * i.height for i in images)
    boxes = [box(i) for i in images]
    cuts = [cut(i, at) for i, at in zip(images, boxes)]
    drawn = sum(i.width * i.height for i in cuts)
    print(f"{len(images)} pictures, {drawn / whole:.0%} of them drawn on")
    with tempfile.TemporaryDirectory() as tmp:
        for kind in FORMATS:
            if kind == "ktx2" and not shutil.which(BASISU):
                continue
            out = [os.path.join(tmp, f"{n}.{kind}") for n in range(len(cuts))]
            each(lambda job: write(*job), list(zip(cuts, out)))
            size = sum(os.path.getsize(p) for p in out)
            off = sum(error(a, unpacked(p)) for a, p in zip(cuts, out)) / len(out)
            fetch, loaded, uncut = size / 1e6, drawn * LOADED[kind] / 1e6, whole * LOADED[kind] / 1e6
            print(f"{kind:5} {fetch:7.2f} MB to fetch {loaded:7.1f} MB loaded ({uncut:.1f} uncut)", end="")
            print(f"  off by {off:.2f} of 255")


def error(a, b):
    """The mean difference seen, over the drawn part, on white and on black."""
    b = b.crop((0, 0, *a.size))
    total = 0.0
    for ground in ("white", "black"):
        laid = [Image.alpha_composite(Image.new("RGBA", a.size, ground), i).convert("RGB") for i in (a, b)]
        bins = ImageChops.difference(*laid).convert("L").histogram(a.getchannel("A").point(lambda v: 255 if v else 0))
        total += sum(n * v for v, n in enumerate(bins)) / max(1, sum(bins))
    return total / 2


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    does = ap.add_subparsers(dest="does", required=True)
    for name, run in (("convert", convert), ("weigh", weigh), ("check", check)):
        p = does.add_parser(name)
        p.add_argument("pictures", nargs="+")
        p.set_defaults(run=run)
        if name == "convert":
            p.add_argument("--to", default="webp")
            p.add_argument("--out", required=True)
            p.add_argument("--whole", action="store_true", help="not cut to what is drawn")
    args = ap.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
