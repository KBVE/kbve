"""Turn material_extract.py's material graphs into the game's surfaces.json:
what each of a pack's materials does beyond what the bake drew, as effects
the game's surface material (game/src/surface) draws. Plain Python, run by
export_city.sh.

    python3 -I surfaces_to_game.py <materials.json> <packs/<name>.json> <out dir>

Modular three ways:
  - the pack's rules file (bake/packs/<name>.json) says which of its base
    materials is which family; a new pack is a new rules file;
  - each family below is one function from an Unreal material instance's
    parameters to effects; a new kind of material is a new function;
  - the effects are the game's own vocabulary, not Unreal's: a new pack
    from another engine, or one written by hand, writes the same file.

surfaces.json, schema 1, keyed by the glTF material's name (the material
instance's, as city_export.py names them):

  { "schema": 1, "surfaces": { "<material>": { <effect>: {...}, ... } } }

effects (frames as glTF's: metres, y up; speeds per second):
  glow       {colour: [r, g, b], strength}: emitted light, linear; on an
             unlit surface, its colour
  scanlines  {base: {texture, uv}, band: {texture, uv, tile, speed: [u, v]},
              mix, noise: {texture, uv, tile, speed}, exp}: its opacity,
             mix(base, band, mix) * noise ^ exp, each texture's red, uv the
             mesh's UV set (0 or 1), textures under surfaces/ as KTX2
  uv_scroll  {speed: [u, v]}: its textures slide over it
  sway       {kind: "flutter", wind: [x, y, z], exp}: each vertex moves
             along wind times its height (cm, Unreal's local z) times
             sin(2 pi (height - time)) ^ exp, as Unreal's cloth did
             {kind: "grass", strength}: each vertex leans with the wind by
             strength times its height over the piece's foot
             {kind: "banner", strength}: each vertex is pushed across the
             cloth's face (the mesh's z) by the wind and a wave running down
             it, by strength times its depth under the piece's foot

A rules file's "instances" names material instances whose family is not
their base material's: a flag made from a vegetation master is a banner.
"""
import json
import os
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

# Textures a tiling effect samples are drawn small: they repeat many times
# over a surface.
TILING_MAX = 1024
FAMILIES = {}


def family(name):
    def register(fn):
        FAMILIES[name] = fn
        return fn
    return register


def linear(colour):
    return [round(c, 4) for c in colour[:3]]


def ue_to_gltf(v):
    x, y, z = v[:3]
    return [round(x, 4), round(z, 4), round(y, 4)]


@family("hologram")
def hologram(mi, base, texture):
    s, v = mi["scalars"], mi["vectors"]
    opacity = base["outputs"]["opacity"]

    def sampler(at):
        """The texture node under `at` (itself or its first child), with its UV
        set, tiling and panner speed: (texture path, uv, tile param, speed)."""
        node = at
        while node and node["class"] != "TextureSample":
            node = (node.get("inputs") or [None])[0]
        uv, tile, speed = node.get("const_coordinate", 0), None, [0.0, 0.0]
        for panner in node.get("inputs", []):
            if panner["class"] != "Panner":
                continue
            coords, rate = panner["inputs"][0], panner["inputs"][1]
            for c in coords.get("inputs", []):
                if c["class"] == "TextureCoordinate":
                    uv = c.get("coordinate_index", 0)
                if c["class"] == "ScalarParameter":
                    tile = c["parameter_name"]
            speed = [c.get("r", 0.0) for c in rate["inputs"]]
        return node["texture"], uv, tile, speed

    lerp, power = opacity["inputs"]
    base_tex, base_uv, _, _ = sampler(lerp["inputs"][0])
    band_tex, band_uv, band_tile, band_speed = sampler(lerp["inputs"][1])
    noise_tex, noise_uv, noise_tile, noise_speed = sampler(power["inputs"][0])
    tile = lambda name: s.get(name, defaults(base).get(name, 1.0))  # noqa: E731
    return {
        "glow": {"colour": linear(v.get("Emissive Color", [1, 1, 1])), "strength": s.get("Emissive", 1.0)},
        "scanlines": {
            "base": {"texture": texture(base_tex, "colour", None), "uv": base_uv},
            "band": {"texture": texture(band_tex, "data", TILING_MAX), "uv": band_uv,
                     "tile": tile(band_tile), "speed": band_speed},
            "mix": lerp.get("const_alpha", 0.5),
            "noise": {"texture": texture(noise_tex, "data", TILING_MAX), "uv": noise_uv,
                      "tile": tile(noise_tile), "speed": noise_speed},
            "exp": s.get("Exp", defaults(base).get("Exp", 1.0)),
        },
    }


@family("panning_glow")
def panning_glow(mi, base, texture):
    s = mi["scalars"]
    speed = [s.get("X", 0.0), s.get("0", 0.0)]
    return {"uv_scroll": {"speed": speed}} if any(speed) else {}


@family("flutter")
def flutter(mi, base, texture):
    wind = mi["vectors"].get("Wind", defaults(base, "vectors").get("Wind", [0, 0, 0]))
    if not any(wind[:3]):
        return {}
    return {"sway": {"kind": "flutter", "wind": ue_to_gltf(wind), "exp": mi["scalars"].get("Exp", 1.0)}}


@family("banner")
def banner(mi, base, texture):
    return {"sway": {"kind": "banner", "strength": mi["scalars"].get("Strength", 0.05)}}


@family("grass_wind")
def grass_wind(mi, base, texture):
    strength = mi["scalars"].get("WindIntensity (S)", 0.0)
    return {"sway": {"kind": "grass", "strength": strength}} if strength else {}


def defaults(base, kind="scalars"):
    """A base material's parameters' own defaults, from its graph."""
    found = {}

    def walk(node):
        if not node:
            return
        if node.get("parameter_name") is not None and "default_value" in node:
            found[node["parameter_name"]] = node["default_value"]
        for child in node.get("inputs", []):
            walk(child)
    for tree in base["outputs"].values():
        walk(tree)
    if kind == "vectors":
        return {k: v for k, v in found.items() if isinstance(v, list)}
    return {k: v for k, v in found.items() if not isinstance(v, list)}


def main():
    src, rules_path, out = sys.argv[1:4]
    import city_to_game
    from PIL import Image

    raw = json.load(open(src))
    pack = json.load(open(rules_path))
    rules = pack["families"]
    instances = pack.get("instances", {})
    raw_textures = os.path.join(os.path.dirname(os.path.abspath(src)), "textures")
    folder = os.path.join(out, "surfaces")
    made = {}

    def texture(path, role, most):
        stem = path.rsplit("/", 1)[-1]
        if stem in made:
            return made[stem]
        os.makedirs(folder, exist_ok=True)
        image = Image.open(os.path.join(raw_textures, stem + ".png"))
        if image.mode.startswith("I"):
            image = image.point(lambda v: v / 257).convert("L")
        # Each effect reads a texture's red: one channel kept.
        image = image.convert("RGB").getchannel("R")
        if most and max(image.size) > most:
            image = image.resize((most, most), Image.LANCZOS)
        source = os.path.join(folder, stem + ".src.png")
        image.save(source)
        city_to_game.encode(source, os.path.join(folder, stem + ".ktx2"), role)
        made[stem] = f"surfaces/{stem}.ktx2"
        return made[stem]

    bases = {path.rsplit("/", 1)[-1]: info for path, info in raw["materials"].items()}
    surfaces = {}
    for path, mi in sorted(raw["instances"].items()):
        root = (mi["parents"][-1] if mi["parents"] else "").rsplit("/", 1)[-1]
        kind = instances.get(path.rsplit("/", 1)[-1], rules.get(root))
        if not kind:
            continue
        effects = FAMILIES[kind](mi, bases[root], texture)
        if effects:
            surfaces[path.rsplit("/", 1)[-1]] = effects
    if os.path.isdir(folder) and not made:
        shutil.rmtree(folder)
    with open(os.path.join(out, "surfaces.json"), "w") as f:
        json.dump({"schema": 1, "surfaces": surfaces}, f, indent=1)
    kinds = {}
    for effects in surfaces.values():
        for effect in effects:
            kinds[effect] = kinds.get(effect, 0) + 1
    print("surfaces_to_game:", len(surfaces), "materials", kinds, "textures", sorted(made))


if __name__ == "__main__":
    main()
