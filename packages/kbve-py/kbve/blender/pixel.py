"""Eevee set up to render pixel art: one sample, no pixel filter, nearest
texels, and shading that bands light into a fixed palette through an ordered
dither.

The approach of Lucas Roedel's Pixel Art Rendering addon, written here so a
bake needs no addon installed. Nothing imports ``bpy``: callers pass the scene
and ``bpy.data``, so the pure parts load and test outside Blender.
"""

import math

LIGHT_PREFIX = "kbve_pixel_light_"


def setup(scene, size: int) -> None:
    render = scene.render
    render.engine = "BLENDER_EEVEE"
    scene.eevee.taa_render_samples = 1
    scene.eevee.taa_samples = 1
    scene.eevee.use_taa_reprojection = False
    render.filter_size = 0.0
    # Freestyle outlines every edge, which at sprite size is every pixel.
    render.use_freestyle = False
    render.resolution_x = render.resolution_y = size
    render.resolution_percentage = 100
    render.film_transparent = True
    render.image_settings.file_format = "PNG"
    render.image_settings.color_mode = "RGBA"
    scene.view_settings.view_transform = "Standard"


def nearest_textures(data, texels: int) -> None:
    """Shrink every image to ``texels`` square and sample it unfiltered, so a
    texture reads as a few flat pixels rather than noise."""
    for image in data.images:
        if image.size[0] > 0 and image.name != "Render Result" and not image.name.startswith("kbve_bayer"):
            image.scale(texels, texels)
    for material in data.materials:
        for node in material.node_tree.nodes if material.node_tree else []:
            if node.type == "TEX_IMAGE":
                node.interpolation = "Closest"


# ── pure ─────────────────────────────────────────────────────────────

def bayer(n: int) -> list[list[float]]:
    """The n x n ordered-dither thresholds, n a power of two, centred in
    (0, 1) so no cell is a threshold nothing passes or everything does."""
    if n < 1 or n & (n - 1):
        raise ValueError(f"bayer size must be a power of two, not {n}")
    m = [[0]]
    while len(m) < n:
        k = len(m)
        m = [
            [4 * m[y % k][x % k] + (0, 2, 3, 1)[(y // k) * 2 + x // k] for x in range(2 * k)]
            for y in range(2 * k)
        ]
    return [[(v + 0.5) / (n * n) for v in row] for row in m]


def srgb_to_linear(c: float) -> float:
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def parse_palette(text: str) -> list[tuple[float, float, float, float]]:
    """``"#1a1c2c,#5d275d"`` dark to light, as linear RGBA for a colour ramp."""
    colors = []
    for part in text.split(","):
        h = part.strip().lstrip("#")
        if len(h) != 6:
            raise ValueError(f"not a #rrggbb colour: {part!r}")
        rgb = [srgb_to_linear(int(h[i:i + 2], 16) / 255) for i in (0, 2, 4)]
        colors.append((*rgb, 1.0))
    if len(colors) < 2:
        raise ValueError("a palette needs at least two colours")
    return colors


def shades(base, count: int = 5) -> list[tuple[float, float, float, float]]:
    """``count`` bands of one linear colour, from near black to a lifted
    highlight, so a model can be toon-shaded without choosing a palette."""
    out = []
    for i in range(count):
        t = i / (count - 1)
        lift = max(0.0, t - 0.75) * 0.6
        out.append(tuple(min(1.0, c * (0.08 + 0.92 * t) + lift) for c in base[:3]) + (1.0,))
    return out


def stops(count: int) -> list[float]:
    """Where each band starts on the ramp. Darker bands are narrower: lit
    surfaces spend most of their range in the middle and top."""
    return [0.0] + [(i / count) ** 1.6 for i in range(1, count)]


def turned_frame(points, center, pitch: float, margin: float = 1.04) -> float:
    """The ortho scale that keeps every point in a square render at every
    facing, the model turning about a vertical axis through ``center`` under
    a camera ``pitch`` degrees above level.

    A point ``d`` off the axis sweeps the screen ``d`` either side, and rises
    and falls ``d * sin(pitch)`` as it comes round toward the camera and away.
    """
    lean = math.sin(math.radians(pitch))
    rise = math.cos(math.radians(pitch))
    half = 0.0
    for x, y, z in points:
        d = math.hypot(x - center[0], y - center[1])
        up = (z - center[2]) * rise
        half = max(half, d, abs(up + d * lean), abs(up - d * lean))
    return 2 * half * margin


def exposure(sun_strengths, world_light: float = 0.0) -> float:
    """Scale that puts white diffuse at its brightest, square to the sun and
    lifted by the world, at the top of the ramp. A sun of strength E lights
    it to E / pi; a uniform world of strength A adds A."""
    peak = sum(sun_strengths) / math.pi + world_light
    return 1.0 / peak if peak > 0 else 1.0


def ambient(world) -> float:
    """A uniform world background's light, as luminance."""
    if world is None or world.node_tree is None:
        return 0.0
    background = world.node_tree.nodes.get("Background")
    if background is None or background.inputs["Color"].is_linked:
        return 0.0
    r, g, b = background.inputs["Color"].default_value[:3]
    return (0.2126 * r + 0.7152 * g + 0.0722 * b) * background.inputs["Strength"].default_value


def rig(center, radius: float) -> list[tuple[str, tuple, tuple, float]]:
    """Three point lights, pure red, green and blue, from three sides of a
    model: (channel, colour, location, watts). Each colour channel of a lit
    surface is then one light's contribution, which the tri material reads
    apart."""
    out = []
    for channel, color, azimuth, elevation, watts in (
        ("R", (1.0, 0.0, 0.0), -30, 25, 40),
        ("G", (0.0, 1.0, 0.0), 135, 35, 40),
        ("B", (0.0, 0.0, 1.0), -100, 60, 25),
    ):
        a, e = math.radians(azimuth), math.radians(elevation)
        d = radius * 2.5
        at = (
            center[0] + d * math.cos(e) * math.cos(a),
            center[1] + d * math.cos(e) * math.sin(a),
            center[2] + d * math.sin(e),
        )
        # Point lights fall off with distance squared; scaled so the model
        # is lit the same whatever its size.
        out.append((channel, color, at, watts * d * d))
    return out


# ── node building ────────────────────────────────────────────────────

def _socket(sockets, identifier):
    for s in sockets:
        if s.identifier == identifier:
            return s
    raise KeyError(identifier)


def bayer_image(data, n: int = 4):
    name = f"kbve_bayer_{n}"
    image = data.images.get(name)
    if image is None:
        image = data.images.new(name, n, n, alpha=False)
    # Thresholds, not colour: decoded as sRGB they would bunch toward black.
    image.colorspace_settings.name = "Non-Color"
    values = bayer(n)
    pixels = []
    # Blender stores rows bottom-up.
    for row in reversed(values):
        for v in row:
            pixels += [v, v, v, 1.0]
    image.pixels.foreach_set(pixels)
    image.update()
    image.pack()
    image.use_fake_user = True
    return image


def _driven(nodes, scene, axis, n):
    value = nodes.new("ShaderNodeValue")
    fcurve = value.outputs[0].driver_add("default_value")
    var = fcurve.driver.variables.new()
    var.name = "res"
    var.targets[0].id_type = "SCENE"
    var.targets[0].id = scene
    var.targets[0].data_path = f"render.resolution_{axis}"
    # A simple expression, so it runs with autoexec off.
    fcurve.driver.expression = f"res / {n}"
    return value


def dither_group(data, scene, n: int = 4):
    """A node group whose output is the Bayer threshold under each rendered
    pixel: window coordinates scaled so one texel lands on one pixel."""
    name = f"kbve_dither_{n}"
    group = data.node_groups.get(name)
    if group is not None:
        data.node_groups.remove(group)
    group = data.node_groups.new(name, "ShaderNodeTree")
    group.interface.new_socket("Threshold", in_out="OUTPUT", socket_type="NodeSocketFloat")
    nodes, links = group.nodes, group.links

    coord = nodes.new("ShaderNodeTexCoord")
    scale = nodes.new("ShaderNodeCombineXYZ")
    links.new(_driven(nodes, scene, "x", n).outputs[0], scale.inputs[0])
    links.new(_driven(nodes, scene, "y", n).outputs[0], scale.inputs[1])
    tile = nodes.new("ShaderNodeVectorMath")
    tile.operation = "MULTIPLY"
    links.new(_socket(coord.outputs, "Window"), tile.inputs[0])
    links.new(scale.outputs[0], tile.inputs[1])
    tex = nodes.new("ShaderNodeTexImage")
    tex.image = bayer_image(data, n)
    tex.interpolation = "Closest"
    tex.extension = "REPEAT"
    links.new(tile.outputs[0], tex.inputs[0])
    out = nodes.new("NodeGroupOutput")
    links.new(tex.outputs["Color"], out.inputs[0])
    return group


def _fresh(data, name):
    old = data.materials.get(name)
    if old is not None:
        data.materials.remove(old)
    material = data.materials.new(name)
    material.use_nodes = True
    nodes = material.node_tree.nodes
    for node in list(nodes):
        if node.type != "OUTPUT_MATERIAL":
            nodes.remove(node)
    return material


def _band(tree, light, threshold, palette, dither):
    """light -> soft-light with the dither -> constant ramp. Returns the ramp."""
    nodes, links = tree.nodes, tree.links
    mix = nodes.new("ShaderNodeMix")
    mix.data_type = "RGBA"
    mix.blend_type = "SOFT_LIGHT"
    _socket(mix.inputs, "Factor_Float").default_value = dither
    links.new(light, _socket(mix.inputs, "A_Color"))
    links.new(threshold, _socket(mix.inputs, "B_Color"))
    ramp = nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.interpolation = "CONSTANT"
    elements = ramp.color_ramp.elements
    while len(elements) > 1:
        elements.remove(elements[-1])
    for at, color in zip(stops(len(palette)), palette):
        element = elements[0] if at == 0.0 else elements.new(at)
        element.color = color
    links.new(_socket(mix.outputs, "Result_Color"), ramp.inputs["Fac"])
    return ramp


def _lit(tree, base, scale):
    nodes, links = tree.nodes, tree.links
    bsdf = nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = base
    to_rgb = nodes.new("ShaderNodeShaderToRGB")
    links.new(bsdf.outputs[0], to_rgb.inputs[0])
    if scale == 1.0:
        return to_rgb.outputs["Color"]
    scaled = nodes.new("ShaderNodeVectorMath")
    scaled.operation = "SCALE"
    links.new(to_rgb.outputs["Color"], scaled.inputs[0])
    _socket(scaled.inputs, "Scale").default_value = scale
    return scaled.outputs["Vector"]


def _emit(tree, color):
    emission = tree.nodes.new("ShaderNodeEmission")
    tree.links.new(color, emission.inputs["Color"])
    out = next(n for n in tree.nodes if n.type == "OUTPUT_MATERIAL")
    tree.links.new(emission.outputs[0], out.inputs["Surface"])


def toon_material(data, scene, palette, name="kbve_pixel_toon", dither=0.2, bayer_size=4, scale=1.0):
    """Lit by whatever lights the scene has, banded into ``palette``."""
    material = _fresh(data, name)
    tree = material.node_tree
    threshold = tree.nodes.new("ShaderNodeGroup")
    threshold.node_tree = dither_group(data, scene, bayer_size)
    lit = _lit(tree, (1.0, 1.0, 1.0, 1.0), scale)
    ramp = _band(tree, lit, threshold.outputs[0], palette, dither)
    _emit(tree, ramp.outputs["Color"])
    return material


def tri_material(data, scene, palettes, name="kbve_pixel_tri", dither=0.2, bayer_size=4):
    """For the tri-light rig: red, green and blue light each banded into its
    own palette (``palettes`` keyed R, G, B), the brightest band winning."""
    material = _fresh(data, name)
    tree = material.node_tree
    nodes, links = tree.nodes, tree.links
    threshold = nodes.new("ShaderNodeGroup")
    threshold.node_tree = dither_group(data, scene, bayer_size)
    lit = _lit(tree, (1.0, 1.0, 1.0, 1.0), 1.0)
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(lit, split.inputs["Color"])
    ramps = [
        _band(tree, split.outputs[i], threshold.outputs[0], palettes[c], dither)
        for i, c in enumerate("RGB")
    ]
    result = ramps[0].outputs["Color"]
    for ramp in ramps[1:]:
        lighten = nodes.new("ShaderNodeMix")
        lighten.data_type = "RGBA"
        lighten.blend_type = "LIGHTEN"
        _socket(lighten.inputs, "Factor_Float").default_value = 1.0
        links.new(result, _socket(lighten.inputs, "A_Color"))
        links.new(ramp.outputs["Color"], _socket(lighten.inputs, "B_Color"))
        result = _socket(lighten.outputs, "Result_Color")
    _emit(tree, result)
    return material


def tri_lights(data, collection, world, center, radius):
    """Replace any previous rig, and darken the world so ambient light does
    not leak into every channel at once."""
    for obj in list(data.objects):
        if obj.name.startswith(LIGHT_PREFIX):
            data.objects.remove(obj, do_unlink=True)
    for light in list(data.lights):
        if light.name.startswith(LIGHT_PREFIX):
            data.lights.remove(light, do_unlink=True)
    made = []
    for channel, color, at, watts in rig(center, radius):
        name = LIGHT_PREFIX + channel
        light = data.lights.new(name, "POINT")
        light.color = color
        light.energy = watts
        obj = data.objects.new(name, light)
        collection.objects.link(obj)
        obj.location = at
        made.append(obj)
    if world is not None and world.node_tree is not None:
        background = world.node_tree.nodes.get("Background")
        if background is not None:
            background.inputs["Strength"].default_value = 0.0
    return made


def assign(objects, material) -> None:
    """Every slot of every object takes ``material``."""
    for obj in objects:
        slots = obj.data.materials
        if len(slots) == 0:
            slots.append(material)
        for i in range(len(slots)):
            slots[i] = material
