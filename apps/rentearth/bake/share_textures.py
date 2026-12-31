"""Take a .glb's images out into one folder every piece of gear shares, named
by what is in them, and point the file at them.

A piece is fitted to each character it is worn by, and only its points move:
its maps are the same for every character, and for every piece cut from the
same sheet. Kept inside each file, each was loaded once per character and
per piece; out in one folder by their contents, the game loads each once.

    python3 -I share_textures.py <shared folder> <piece.glb> [...]

The binary chunk is rewritten without the images' bytes.
"""
import hashlib
import json
import os
import struct
import sys

EXTENSION = {"image/jpeg": ".jpg", "image/png": ".png"}


def chunks(blob):
    length = struct.unpack_from("<I", blob, 8)[0]
    at, found = 12, {}
    while at < length:
        size, kind = struct.unpack_from("<II", blob, at)
        found[kind] = blob[at + 8 : at + 8 + size]
        at += 8 + size
    return json.loads(found[0x4E4F534A]), found.get(0x004E4942, b"")


def padded(data, fill):
    return data + fill * (-len(data) % 4)


def share(folder, path):
    gltf, binary = chunks(open(path, "rb").read())
    images = gltf.get("images", [])
    gone = set()
    for image in images:
        if "bufferView" not in image:
            continue
        view = gltf["bufferViews"][image["bufferView"]]
        data = binary[view.get("byteOffset", 0) : view.get("byteOffset", 0) + view["byteLength"]]
        name = hashlib.sha1(data).hexdigest()[:16] + EXTENSION.get(image.get("mimeType"), ".png")
        target = os.path.join(folder, name)
        if not os.path.isfile(target):
            os.makedirs(folder, exist_ok=True)
            with open(target, "wb") as f:
                f.write(data)
        gone.add(image.pop("bufferView"))
        image.pop("mimeType", None)
        image["uri"] = os.path.relpath(target, os.path.dirname(path)).replace(os.sep, "/")
    if not gone:
        return 0
    # Every view but the images', packed again in order, and renumbered.
    kept, renumber, packed = [], {}, b""
    for index, view in enumerate(gltf["bufferViews"]):
        if index in gone:
            continue
        data = binary[view.get("byteOffset", 0) : view.get("byteOffset", 0) + view["byteLength"]]
        packed = padded(packed, b"\0")
        view = dict(view, byteOffset=len(packed))
        packed += data
        renumber[index] = len(kept)
        kept.append(view)
    gltf["bufferViews"] = kept
    for accessor in gltf.get("accessors", []):
        if "bufferView" in accessor:
            accessor["bufferView"] = renumber[accessor["bufferView"]]
        sparse = accessor.get("sparse")
        if sparse:
            for part in ("indices", "values"):
                sparse[part]["bufferView"] = renumber[sparse[part]["bufferView"]]
    packed = padded(packed, b"\0")
    gltf["buffers"] = [{"byteLength": len(packed)}]
    text = padded(json.dumps(gltf, separators=(",", ":")).encode(), b" ")
    out = struct.pack("<II", len(text), 0x4E4F534A) + text + struct.pack("<II", len(packed), 0x004E4942) + packed
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, 12 + len(out)) + out)
    return len(gone)


folder = sys.argv[1]
for path in sys.argv[2:]:
    print("share_textures:", os.path.basename(path), share(folder, path), "images out, now", os.path.getsize(path))
