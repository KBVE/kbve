"""Every material a piece is made of, made once. Photographs are the CC0
Poly Haven textures in tools/kit/textures; see the README for credits."""

import os

import bpy

from . import scene  # noqa: F401  (the scene is reset before a material exists)
from .grid import DENSITY, ROOT2

TEXTURES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "textures")
ROCK = os.path.join(TEXTURES, "rock_wall_16_diff_1k.jpg")
OAK = os.path.join(TEXTURES, "oak_wood_planks_diff_1k.jpg")
CLAY_TILES = os.path.join(TEXTURES, "clay_roof_tiles_diff_1k.jpg")
STUCCO = os.path.join(TEXTURES, "white_stucco_02_diff_1k.jpg")
SLATES = os.path.join(TEXTURES, "roof_slates_02_diff_1k.jpg")


def image(path, size=64):
    img = bpy.data.images.load(os.path.abspath(path))
    img.scale(size * DENSITY, size * DENSITY)
    return img


def new_material(name, roughness=0.9):
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = roughness
    return material, material.node_tree.nodes, material.node_tree.links, shader


def stone(name="Stone", value=2.6):
    material, nodes, links, shader = new_material(name, 0.95)
    # The texture is near black; lifted and warmed toward the gate mound's tan.
    lift = nodes.new("ShaderNodeHueSaturation")
    lift.inputs["Value"].default_value = value
    lift.inputs["Saturation"].default_value = 0.8
    warm = nodes.new("ShaderNodeMix")
    warm.data_type = "RGBA"
    warm.blend_type = "MULTIPLY"
    warm.inputs[0].default_value = 0.5
    warm.inputs[7].default_value = (1.0, 0.86, 0.68, 1.0)
    # World-placed, so two pieces side by side carry one wall's courses.
    where = nodes.new("ShaderNodeNewGeometry")
    scale = nodes.new("ShaderNodeVectorMath")
    scale.operation = "SCALE"
    scale.inputs["Scale"].default_value = 0.25
    tex = nodes.new("ShaderNodeTexImage")
    tex.image = image(ROCK)
    tex.interpolation = "Closest"
    tex.projection = "BOX"
    tex.projection_blend = 0.1
    bump = nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = 0.6
    links.new(where.outputs["Position"], scale.inputs[0])
    links.new(scale.outputs["Vector"], tex.inputs["Vector"])
    links.new(tex.outputs["Color"], lift.inputs["Color"])
    links.new(lift.outputs["Color"], warm.inputs[6])
    links.new(warm.outputs[2], shader.inputs["Base Color"])
    links.new(tex.outputs["Color"], bump.inputs["Height"])
    links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    return material


def wood(name="Wood", upright=False, shade=1.0):
    """Oak cut into planks by a brick pattern's mortar, the texture's own
    seams being too faint to survive the shrink. `upright` stands the planks
    on end along whichever wall the face is in; `shade` darkens the grain."""
    material, nodes, links, shader = new_material(name, 0.8)
    where = nodes.new("ShaderNodeNewGeometry")
    tex = nodes.new("ShaderNodeTexImage")
    tex.image = image(OAK)
    tex.interpolation = "Closest"
    tex.projection = "BOX"
    tex.projection_blend = 0.1
    scale = nodes.new("ShaderNodeVectorMath")
    scale.operation = "SCALE"
    scale.inputs["Scale"].default_value = 0.35
    links.new(where.outputs["Position"], scale.inputs[0])
    links.new(scale.outputs["Vector"], tex.inputs["Vector"])
    aged = nodes.new("ShaderNodeHueSaturation")
    aged.inputs["Value"].default_value = shade
    links.new(tex.outputs["Color"], aged.inputs["Color"])
    darker = nodes.new("ShaderNodeHueSaturation")
    darker.inputs["Value"].default_value = 0.8
    links.new(aged.outputs["Color"], darker.inputs["Color"])
    planks = nodes.new("ShaderNodeTexBrick")
    planks.inputs["Scale"].default_value = 1.0
    planks.inputs["Brick Width"].default_value = 2.0 if not upright else 4.0
    planks.inputs["Row Height"].default_value = 0.25 if not upright else 0.2
    planks.inputs["Mortar Size"].default_value = 0.03
    planks.inputs["Mortar"].default_value = (0.12, 0.07, 0.04, 1.0)
    planks.offset = 0.5
    if upright:
        split = nodes.new("ShaderNodeSeparateXYZ")
        across = nodes.new("ShaderNodeMath")
        across.operation = "ADD"
        join = nodes.new("ShaderNodeCombineXYZ")
        links.new(where.outputs["Position"], split.inputs[0])
        links.new(split.outputs["X"], across.inputs[0])
        links.new(split.outputs["Y"], across.inputs[1])
        links.new(split.outputs["Z"], join.inputs["X"])
        links.new(across.outputs[0], join.inputs["Y"])
        links.new(join.outputs[0], planks.inputs["Vector"])
    else:
        links.new(where.outputs["Position"], planks.inputs["Vector"])
    links.new(aged.outputs["Color"], planks.inputs["Color1"])
    links.new(darker.outputs["Color"], planks.inputs["Color2"])
    links.new(planks.outputs["Color"], shader.inputs["Base Color"])
    return material


def plaster(name="Plaster", wash=(1.0, 0.86, 0.62)):
    """Whitewash, its grain too fine to survive: a warm off-white kept dark
    enough that its lit face does not clip against the stone's. `wash` is
    what the lime is washed with."""
    material, nodes, links, shader = new_material(name, 0.95)
    where = nodes.new("ShaderNodeNewGeometry")
    scale = nodes.new("ShaderNodeVectorMath")
    scale.operation = "SCALE"
    scale.inputs["Scale"].default_value = 0.5
    tex = nodes.new("ShaderNodeTexImage")
    tex.image = image(STUCCO, 32)
    tex.interpolation = "Closest"
    tex.projection = "BOX"
    tex.projection_blend = 0.1
    tint = nodes.new("ShaderNodeMix")
    tint.data_type = "RGBA"
    tint.blend_type = "MULTIPLY"
    tint.inputs[0].default_value = 1.0
    tint.inputs[7].default_value = (*wash, 1.0)
    links.new(where.outputs["Position"], scale.inputs[0])
    links.new(scale.outputs["Vector"], tex.inputs["Vector"])
    links.new(tex.outputs["Color"], tint.inputs[6])
    links.new(tint.outputs[2], shader.inputs["Base Color"])
    return material


def tiles(name, path, tint, width, mortar, value=1.0):
    """Roofing in courses down the slope, through the UVs every roof piece
    writes as (along the ridge, along the slope): a box projection smears a
    forty-five degree face across two axes."""
    material, nodes, links, shader = new_material(name, 0.85)
    # The sky's sheen turns a dark joint pale blue at this angle.
    shader.inputs["Specular IOR Level"].default_value = 0.1
    coords = nodes.new("ShaderNodeUVMap")
    scale = nodes.new("ShaderNodeVectorMath")
    scale.operation = "SCALE"
    scale.inputs["Scale"].default_value = 0.04
    tex = nodes.new("ShaderNodeTexImage")
    # Shrunk hard: at full size the photo is a blotch in every tile.
    tex.image = image(path, 16)
    tex.interpolation = "Closest"
    links.new(coords.outputs["UV"], scale.inputs[0])
    links.new(scale.outputs["Vector"], tex.inputs["Vector"])
    lift = nodes.new("ShaderNodeHueSaturation")
    lift.inputs["Value"].default_value = value
    links.new(tex.outputs["Color"], lift.inputs["Color"])
    warm = nodes.new("ShaderNodeMix")
    warm.data_type = "RGBA"
    warm.blend_type = "MULTIPLY"
    warm.inputs[0].default_value = 1.0
    warm.inputs[7].default_value = tint
    links.new(lift.outputs["Color"], warm.inputs[6])
    darker = nodes.new("ShaderNodeHueSaturation")
    darker.inputs["Value"].default_value = 0.82
    links.new(warm.outputs[2], darker.inputs["Color"])

    def op(kind, a, b=None):
        node = nodes.new("ShaderNodeMath")
        node.operation = kind
        for i, v in enumerate((a, b)):
            if v is None:
                continue
            if isinstance(v, (int, float)):
                node.inputs[i].default_value = v
            else:
                links.new(v, node.inputs[i])
        return node.outputs[0]

    # Courses by hand: a brick texture's mortar is a grid of blots at this
    # size. Six to a tile of slope, so a course ends where a piece does.
    split = nodes.new("ShaderNodeSeparateXYZ")
    links.new(coords.outputs["UV"], split.inputs[0])
    row = op("DIVIDE", split.outputs["Y"], ROOT2 / 6)
    within = op("FRACT", row)
    stagger = op("MULTIPLY", op("FLOOR", row), 0.5)
    across = op("FRACT", op("ADD", op("DIVIDE", split.outputs["X"], width), stagger))
    line = op("MAXIMUM", op("LESS_THAN", within, 0.2), op("LESS_THAN", across, 0.14))
    shade = nodes.new("ShaderNodeMix")
    shade.data_type = "RGBA"
    links.new(op("MULTIPLY", op("SUBTRACT", 1.0, within), 0.8), shade.inputs[0])
    links.new(warm.outputs[2], shade.inputs[6])
    links.new(darker.outputs["Color"], shade.inputs[7])
    out = nodes.new("ShaderNodeMix")
    out.data_type = "RGBA"
    links.new(line, out.inputs[0])
    links.new(shade.outputs[2], out.inputs[6])
    out.inputs[7].default_value = mortar
    links.new(out.outputs[2], shader.inputs["Base Color"])
    return material


def flat(name, color, roughness=0.9, glow=0.0):
    material, nodes, links, shader = new_material(name, roughness)
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    if glow:
        shader.inputs["Emission Color"].default_value = (*color, 1.0)
        shader.inputs["Emission Strength"].default_value = glow
    return material


def holdout(name):
    """Nothing: what it covers renders clear, for a face the game draws
    with another piece."""
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    hold = nodes.new("ShaderNodeHoldout")
    links.new(hold.outputs[0], nodes["Material Output"].inputs["Surface"])
    return material


STONE = stone()
WOOD = wood()
BOARD = wood("Board", upright=True)
PLASTER = plaster()
# A close-studded front's: lime washed with ochre between oak gone dark, so a
# street of them is not the timber frame's cream and honey over again.
OCHRE = plaster("Ochre", (0.93, 0.68, 0.38))
DARK_OAK = wood("DarkOak", shade=0.4)
BARREL_HEAD = flat("BarrelHead", (0.5, 0.3, 0.14))
CLAY = tiles("Clay", CLAY_TILES, (1.0, 0.78, 0.62, 1.0), 0.25, (0.05, 0.015, 0.008, 1.0), 1.25)
CLAY_RIDGE = flat("ClayRidge", (0.3, 0.1, 0.05))
GLASS = flat("Glass", (0.05, 0.07, 0.11), 0.3)
IRON = flat("Iron", (0.06, 0.06, 0.06), 0.6)
IRON_LIT = flat("IronLit", (0.3, 0.29, 0.27), 0.5)
# Stained glass: painted as lit from inside, so a church's windows read as
# glass the camera cannot see through rather than as holes.
STAIN_RED = flat("StainRed", (0.55, 0.05, 0.06), 0.3, glow=0.4)
STAIN_BLUE = flat("StainBlue", (0.06, 0.14, 0.6), 0.3, glow=0.4)
STAIN_GOLD = flat("StainGold", (0.7, 0.48, 0.06), 0.3, glow=0.4)
STAIN_GREEN = flat("StainGreen", (0.07, 0.36, 0.12), 0.3, glow=0.4)
CLOTH = flat("Cloth", (0.42, 0.12, 0.08))
LINEN = flat("Linen", (0.7, 0.66, 0.56))
STRAW = flat("Straw", (0.55, 0.42, 0.18))
SOOT = flat("Soot", (0.02, 0.015, 0.01))
EMBER = flat("Ember", (1.0, 0.35, 0.05), glow=3.0)
# Risers in shadow-dark oak, so a step reads as a lit tread over a dark line.
RISER = flat("Riser", (0.07, 0.035, 0.018))
# And a worn pale nose on each tread, so two steps a tile still count as two.
NOSE = flat("Nose", (0.62, 0.42, 0.22))
PLAYER = flat("Player", (0.75, 0.15, 0.6))

# The village's.
SLATE = tiles("Slate", SLATES, (0.42, 0.48, 0.62, 1.0), 0.3, (0.02, 0.025, 0.035, 1.0), 1.0)
# Thatch is laid in courses with no joints across them: a width no tile reaches.
THATCH = tiles("Thatch", STUCCO, (0.95, 0.7, 0.34, 1.0), 1000.0, (0.36, 0.24, 0.08, 1.0), 0.9)
THATCH_RIDGE = flat("ThatchRidge", (0.32, 0.2, 0.07))
SLATE_RIDGE = flat("SlateRidge", (0.07, 0.08, 0.1))
SOIL = flat("Soil", (0.16, 0.09, 0.04))
LEAF = flat("Leaf", (0.12, 0.3, 0.06))
LEAF2 = flat("Leaf2", (0.3, 0.42, 0.1))
# A field's: ground turned fresh, darker than a garden's worked soil, and
# wheat ripe, a gold the thatch is not.
SOIL_TURNED = flat("SoilTurned", (0.1, 0.055, 0.025))
RIPE = flat("Ripe", (0.8, 0.6, 0.18))
RIPE_EAR = flat("RipeEar", (0.6, 0.4, 0.1))
CANVAS = flat("Canvas", (0.55, 0.1, 0.06))
CANVAS2 = flat("Canvas2", (0.72, 0.64, 0.45))
BREAD = flat("Bread", (0.62, 0.32, 0.08))
BRASS = flat("Brass", (0.7, 0.48, 0.12), 0.4)
WATER = flat("Water", (0.06, 0.16, 0.3), 0.2)
APPLE = flat("Apple", (0.6, 0.06, 0.03))
GREEN = flat("Green", (0.2, 0.4, 0.08))
GLOW = flat("Glow", (1.0, 0.75, 0.3), glow=2.0)
LAMP_GLASS = flat("LampGlass", (0.24, 0.17, 0.07), 0.2)
LAMP_LIT = flat("LampLit", (1.0, 0.56, 0.14), glow=1.1)
PITCH_RAG = flat("PitchRag", (0.16, 0.1, 0.05))
# Bound leather and cloth, dark enough that a gilt band shows on the spine.
BOOKS = [flat(f"Book{k}", c, 0.7) for k, c in enumerate((
    (0.32, 0.05, 0.04), (0.06, 0.1, 0.26), (0.08, 0.2, 0.08), (0.42, 0.24, 0.1),
    (0.07, 0.05, 0.04), (0.45, 0.32, 0.12), (0.22, 0.08, 0.18), (0.5, 0.42, 0.3),
))]
PAGES = flat("Pages", (0.72, 0.66, 0.5))
COBBLE_STONE = stone()
# Albedos well under what they show as: the sun lifts a flat colour about a
# third, and at their first values marble and clay were white.
MARBLE = [flat(f"Marble{k}", c, 0.35) for k, c in enumerate((
    (0.5, 0.48, 0.44), (0.44, 0.43, 0.41), (0.53, 0.5, 0.45), (0.39, 0.39, 0.38),
))]
GRANITE = [flat(f"Granite{k}", c, 0.8) for k, c in enumerate((
    (0.15, 0.155, 0.165), (0.19, 0.19, 0.2), (0.11, 0.115, 0.125), (0.21, 0.2, 0.18),
))]
BRICKS = [flat(f"Brick{k}", c, 0.9) for k, c in enumerate((
    (0.25, 0.045, 0.02), (0.28, 0.06, 0.025), (0.19, 0.035, 0.015), (0.26, 0.08, 0.04),
))]
CLAY_TILES = [flat(f"ClayTile{k}", c, 0.85) for k, c in enumerate((
    (0.38, 0.13, 0.05), (0.42, 0.16, 0.06), (0.33, 0.1, 0.04), (0.44, 0.2, 0.09),
))]
MORTAR = flat("Mortar", (0.2, 0.18, 0.15))
# Plain tones rather than the rock photo: at a cobble's size the photo is speckle
# and the stones' outlines are lost in it.
COBBLE_STONES = [flat(f"Cobble{k}", c, 0.95) for k, c in enumerate((
    (0.2, 0.19, 0.17), (0.25, 0.23, 0.2), (0.3, 0.28, 0.24), (0.23, 0.2, 0.16), (0.34, 0.31, 0.27), (0.18, 0.18, 0.18),
))]

# The city's.
ASHLAR = flat("Ashlar", (0.6, 0.53, 0.42))
BLUE = flat("Blue", (0.08, 0.14, 0.42))
GOLD = flat("Gold", (0.85, 0.62, 0.12), 0.4)
FISH = flat("Fish", (0.42, 0.48, 0.52), 0.35)
GRASS = flat("Grass", (0.2, 0.36, 0.09))
# Worn paler than a wall's rubble: setts of the wall's stone read black.
SETT = stone("Sett", 4.2)
HOLE = holdout("Hole")
# A quay's: its face's blocks a shade under the coping's ashlar, its flags
# greyer, so the edge reads as a course apart from the ground it bounds.
QUAY_STONES = [flat(f"QuayStone{k}", c, 0.85) for k, c in enumerate((
    (0.42, 0.37, 0.29), (0.36, 0.32, 0.26), (0.46, 0.41, 0.33), (0.33, 0.3, 0.25),
))]
QUAY_FLAGS = [flat(f"QuayFlag{k}", c, 0.9) for k, c in enumerate((
    (0.36, 0.33, 0.28), (0.33, 0.31, 0.27), (0.38, 0.35, 0.29), (0.31, 0.3, 0.27),
))]
WET = flat("Wet", (0.1, 0.1, 0.08), 0.4)
# Weed at a quay's waterline: dark and wet at the water, browner and drier in
# the patches it creeps up the stone in.
ALGAE = [flat(f"Algae{k}", c, 0.5) for k, c in enumerate((
    (0.05, 0.07, 0.03), (0.08, 0.1, 0.04), (0.11, 0.12, 0.05), (0.13, 0.11, 0.06),
))]
