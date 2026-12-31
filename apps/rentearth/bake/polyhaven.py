"""Fetch the ground textures biomes.json pins from Poly Haven (CC0) into
game/assets/textures/<id>/: colour, OpenGL normal and packed AO/rough/metal,
the three a terrain layer reads. Skips what is already on disk.

    python3 -I apps/rentearth/bake/polyhaven.py [resolution]
"""
import json
import os
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "game", "assets", "textures")
# Poly Haven's names for the maps, and the file each is kept under.
MAPS = {"Diffuse": "color.jpg", "nor_gl": "normal.jpg", "arm": "arm.jpg"}
AGENT = {"User-Agent": "rentearth-textures"}


def get(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers=AGENT), timeout=60) as r:
        return r.read()


def main():
    with open(os.path.join(HERE, "biomes.json")) as f:
        biomes = json.load(f)
    size = sys.argv[1] if len(sys.argv) > 1 else biomes["resolution"]
    for layer in biomes["layers"]:
        asset = layer["polyhaven"]
        folder = os.path.join(OUT, asset, size)
        os.makedirs(folder, exist_ok=True)
        files = json.loads(get(f"https://api.polyhaven.com/files/{asset}"))
        for kind, name in MAPS.items():
            path = os.path.join(folder, name)
            if os.path.exists(path):
                continue
            data = get(files[kind][size]["jpg"]["url"])
            with open(path + ".part", "wb") as f:
                f.write(data)
            os.replace(path + ".part", path)
            print("polyhaven:", asset, size, name, len(data))
    print("polyhaven: done,", len(biomes["layers"]), "layers at", size)


if __name__ == "__main__":
    main()
