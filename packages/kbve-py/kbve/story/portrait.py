"""A MetaHuman's head drawn as a still, in a hand-drawn style: Blender, run
headless by portrait.sh over the FBX export export_fbx.sh leaves behind.

Works from the face FBX rather than the game's glb, because the glb's face rig
is folded into the head bone and the portrait poses the facial bones. The face
keeps the character's own shape so a portrait is recognisably the one in the
game; only the eyes are opened up, and those are to be redone.

    blender -b -P portrait.py -- <fbx export dir> <out.png> [--gear <dir>] [--looks <looks.json>] [--maps <dir>]

kbve.story.cli builds that command.

STYLE                  ghibli | comic | painted (default comic); painted is
                       moportfolio's cartoon and sponge together, no ink
SHOT                   portrait | body (default portrait); body stands the
                       figure up in the first frame of idle.fbx
ANIM                   motion clips played in turn, each optionally a frame
                       range that may run backwards, e.g. land:28-4,jump,land
                       (a loop that starts and ends standing): <out.png>
                       is taken as a folder and every frame is drawn into it
                       from one camera framed on the whole motion, with
                       frames.json giving where the mouth and head land in
                       each; HOLD holds the first frame that many frames.
                       The clips are made in place, the game moving the
                       figure; ARC lifts it on a parabola (metres) from the
                       jump clip's TAKEOFF frame to the next clip's start.
                       ASPECT sets a body shot's width to its height; SLICE
                       k/n draws every nth frame from the kth, so n runs
                       share a motion
OUTFIT                 what the character wears, as RENTEARTH_OUTFIT takes it
                       (gear.rs): an outfit, or slot=outfit pairs of several,
                       0 for a slot or all of them bare. Pieces are what
                       models/<name>/gear/<outfit>.json lists but carried
                       items; the body under them and the hair under one that
                       hides it are not drawn, as the game does. Set to
                       anything, a bust is framed as a dressed one is
SMILE                  0..1, a closed smile posed on the facial bones by hand,
                       for an export without expressions.json
EXPRESSION             a preset in <export>/expressions.json (expressions.py
                       writes it from the character's DNA with RigLogic)
FACEGAIN               how far past the rig's own reach an expression is
                       pushed (comic: 2 bearded, CLEANGAIN 1.5 not; else 1): a drawn face
                       reads at a glance only when it overacts
EXPRESSIONS            another file of them, whose "postures" say how the body
                       carries each (perform.py writes one a frame)
SPRITES                all, or a comma list of presets: <out.png> is taken as a
                       folder, and each preset is drawn into it on a clear
                       ground, framed alike, with manifest.json giving where
                       the eyes, mouth, chin, head top and feet land
BEARD                  1 draws beard and mustache (default 1)
BACKDROP               1 draws a still on its style's own ground; everything is
                       drawn on a clear one otherwise
DRAFT                  1 leaves out Freestyle's lines, which are most of the
                       time a frame takes: for judging a pose, not to keep
EYES                   0..1, how far the eyes are opened up (default 0: at
                       any opening a blink no longer closes them)
BACK                   how far a bust is drawn from, in metres
NEAR                   left,top,right,bottom in shares of the picture: nothing
                       that lies wholly outside is drawn. Most of a frame's
                       time goes on inking what a blink does not change
YAW                    camera's turn off the face, degrees (default 22)
RENTEARTH_HAIR_COLOR   the hair's linear RGB, over the character's own in
                       looks.json; the same knob fbx_to_glb.py reads
HAIRVAL                hair drawn at this fraction of that colour (default 0.45)
"""
import json
import math
import os
import re
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

argv = sys.argv[sys.argv.index("--") + 1 :]
src, out = argv[0], argv[1]
# Where the game keeps this character's gear, its looks, and the maps of its
# MetaHuman source, as kbve.story.cli passes them.
GIVEN = dict(zip(argv[2::2], argv[3::2]))
tex_dir, hair_dir = os.path.join(src, "textures"), os.path.join(src, "hair")
STYLE = os.environ.get("STYLE", "comic")
COMIC = STYLE == "comic"
PAINTED = STYLE == "painted"
BEARD = os.environ.get("BEARD", "1") == "1"
EYES = float(os.environ.get("EYES", "0"))
SHOT = os.environ.get("SHOT", "portrait")
OUTFIT = os.environ.get("OUTFIT", "")
GEAR_DIR = GIVEN.get("--gear", "")
SLOTS = ("head", "torso", "hands", "legs", "feet")


def worn(text):
    """The pieces worn, by slot; a slot its outfit has no piece for is bare."""
    wears = {}
    for part in (p.strip() for p in text.split(",")):
        slot, pair, outfit = part.partition("=")
        if pair:
            wears[slot] = outfit
        elif part:
            wears.update(dict.fromkeys(SLOTS, part))
    pieces = {}
    for slot, outfit in wears.items():
        if outfit in ("", "0"):
            continue
        with open(os.path.join(GEAR_DIR, f"{outfit}.json")) as f:
            piece = json.load(f)["pieces"].get(slot)
        if piece and not piece.get("item"):
            pieces[slot] = piece
    return pieces


WORN = worn(OUTFIT)
PIECES = list(WORN.values())
ANIM = [c.strip() for c in os.environ.get("ANIM", "").split(",") if c.strip()]
CLIPS = [spec.split(":")[0] for spec in ANIM]
if ANIM:
    SHOT = "body"
SMILE = float(os.environ.get("SMILE", "0"))
EXPRESSION = os.environ.get("EXPRESSION", "")
SPRITES = os.environ.get("SPRITES", "")
PRESETS, POSTURES = {}, {}
if EXPRESSION or SPRITES:
    _evaluated = json.load(open(os.environ.get("EXPRESSIONS", os.path.join(src, "expressions.json"))))
    PRESETS = _evaluated["expressions"]
    POSTURES = _evaluated.get("postures", {})
MOTION = PRESETS.get(EXPRESSION, {}) if EXPRESSION else {}
env = lambda k, d: float(os.environ.get(k, d))
_grooms = os.path.join(hair_dir, "hair.json")
BEARDED = BEARD and os.path.isfile(_grooms) and bool({"beard", "mustache"} & set(json.load(open(_grooms))))
# A beard hides the mouth's corners, so a bearded face is pushed further to
# read as much.
PUSH = 1.0
FACEGAIN = env("FACEGAIN", ("2" if BEARDED else os.environ.get("CLEANGAIN", "1.5")) if COMIC else "1")
# Drawn at this many times the size and averaged down.
SS = int(env("SS", "2"))
LOOK = json.load(open(GIVEN["--looks"])).get(os.path.basename(os.path.normpath(src)), {}) if "--looks" in GIVEN else {}
BACKDROP = os.environ.get("BACKDROP", "") == "1"
DRAFT = os.environ.get("DRAFT", "") == "1"
# Strength of the hard highlights; 0 draws without them, as before.
GLOSS = env("GLOSS", "1")
# An upper lid comes down no further than the rig's own reach, and a brow than
# the look says: pushed as the mouth is, a scowl shuts the eyes.
LIDS = re.compile(r"EyelidUpper|EyelashesUpper")
BROW = re.compile(r"Forehead|Brow|EyesackUpper|EyeParallel")

bpy.ops.wm.read_factory_settings(use_empty=True)
FBX = dict(use_anim=False, automatic_bone_orientation=False, ignore_leaf_bones=False)
bpy.ops.import_scene.fbx(filepath=os.path.join(src, "face.fbx"), **FBX)
arm = next(o for o in bpy.data.objects if o.type == "ARMATURE")
face = next(o for o in bpy.data.objects if o.type == "MESH" and o.name.endswith("FaceMesh_LOD0"))
for o in [o for o in bpy.data.objects if o.type == "MESH" and o is not face]:
    bpy.data.objects.remove(o, do_unlink=True)
slots = json.load(open(os.path.join(tex_dir, "slots.json")))


def slot_texture(prefix):
    return next((v["color"] for k, v in slots.items() if k.startswith(prefix) and "color" in v), None)


def rgba(sockets, name, kind="RGBA"):
    return next(x for x in sockets if x.name == name and x.type == kind)


class Graph:
    def __init__(self, nt):
        self.nt = nt

    def node(self, kind, **inputs):
        n = self.nt.nodes.new(kind)
        for k, v in inputs.items():
            n.inputs[k].default_value = v
        return n

    def link(self, a, b):
        self.nt.links.new(a, b)

    def set(self, sock, v):
        if isinstance(v, (float, int, tuple)):
            sock.default_value = v
        else:
            self.link(v, sock)

    def mix(self, fac, a, b, blend="MIX"):
        x = self.nt.nodes.new("ShaderNodeMix")
        x.data_type, x.blend_type = "RGBA", blend
        self.set(x.inputs["Factor"], fac)
        self.set(rgba(x.inputs, "A"), a)
        self.set(rgba(x.inputs, "B"), b)
        return rgba(x.outputs, "Result")

    def math(self, op, a, b, clamp=False):
        x = self.nt.nodes.new("ShaderNodeMath")
        x.operation, x.use_clamp = op, clamp
        self.set(x.inputs[0], a)
        self.set(x.inputs[1], b)
        return x.outputs[0]

    def hsv(self, col, h=0.5, s=1.0, v=1.0):
        x = self.node("ShaderNodeHueSaturation", Hue=h, Saturation=s, Value=v)
        self.set(x.inputs["Color"], col)
        return x.outputs["Color"]

    def image(self, path, vector=None, data=False):
        t = self.nt.nodes.new("ShaderNodeTexImage")
        t.image = bpy.data.images.load(path, check_existing=True)
        if data:
            t.image.colorspace_settings.name = "Non-Color"
        if vector is not None:
            t.extension = "EXTEND"
            self.link(vector, t.inputs["Vector"])
        return t


def material(name):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    m.node_tree.nodes.remove(m.node_tree.nodes["Principled BSDF"])
    return m, Graph(m.node_tree), m.node_tree.nodes["Material Output"]


def shaded(name, base, image=None, detail=1.0, val=1.0, alpha=None, cutoff=0.12, thresh=0.2, lift=None, gloss=0.0, sheen=None, picture=None, gamma=1.0, spots=True, occlusion=None, shade=None, split=None):
    """Two tones from the key light, as moportfolio's sponge and cartoon shaders
    step them, with halftone dots after its MP_halftone. Ghibli keeps a
    hue-shifted shadow and a faint brush; comic adds solid black in the deepest
    shadow and Ben-Day dots across the midtones."""
    m, g, outn = material(name)
    if image or picture:
        if picture:
            t = g.nt.nodes.new("ShaderNodeTexImage")
            t.image = picture
        else:
            t = g.image(os.path.join(tex_dir, image))
        colour = t.outputs["Color"]
        if gamma != 1.0:
            lifted = g.node("ShaderNodeGamma", Gamma=gamma)
            g.link(colour, lifted.inputs["Color"])
            colour = lifted.outputs["Color"]
        if occlusion:
            ao = g.nt.nodes.new("ShaderNodeTexImage")
            ao.image = occlusion
            ao.image.colorspace_settings.name = "Non-Color"
            red = g.node("ShaderNodeSeparateColor")
            g.link(ao.outputs["Color"], red.inputs[0])
            colour = g.mix(env("WORNAO", "0.8"), colour, g.mix(1.0, colour, red.outputs["Red"], "MULTIPLY"))
        if split:
            cut, pale, flesh = split
            rgb = g.node("ShaderNodeSeparateColor")
            g.link(colour, rgb.inputs[0])
            green_to_red = g.math("DIVIDE", rgb.outputs["Green"], g.math("MAXIMUM", rgb.outputs["Red"], 0.001))
            base = g.mix(g.math("GREATER_THAN", green_to_red, cut), flesh, pale)
        else:
            base = g.mix(detail, base, g.hsv(colour, v=val))
    else:
        base = g.mix(0.0, base, base)
    s2 = g.node("ShaderNodeShaderToRGB")
    g.link(g.node("ShaderNodeBsdfDiffuse").outputs[0], s2.inputs[0])
    lum = s2.outputs["Color"]
    soft = 0.004 if COMIC else 0.015
    mr = g.node("ShaderNodeMapRange")
    g.set(mr.inputs["Value"], lum)
    mr.inputs["From Min"].default_value = thresh - soft
    mr.inputs["From Max"].default_value = thresh + soft
    lit = mr.outputs["Result"]

    light = g.hsv(base, 0.505, 1.15 if COMIC else 1.0, 1.06)
    if lift:
        light = g.mix(1.0, light, lift, "ADD")
    tint = (0.85, 0.7, 0.72, 1) if COMIC else (0.92, 0.72, 0.66, 1) if PAINTED else (0.95, 0.84, 0.82, 1)
    shadow = g.hsv(g.mix(1.0, base, tint, "MULTIPLY"), 0.493, 1.25 if PAINTED else 1.2, shade or (0.7 if COMIC or PAINTED else 0.8))
    col = g.mix(lit, shadow, light)

    tc = g.node("ShaderNodeTexCoord")
    if not COMIC:
        nz = g.node("ShaderNodeTexNoise", Scale=0.25, Detail=15.0, Roughness=0.85)
        g.link(tc.outputs["Object"], nz.inputs["Vector"])
        warp = g.nt.nodes.new("ShaderNodeMix")
        warp.data_type = "VECTOR"
        warp.inputs["Factor"].default_value = 0.6 if PAINTED else 0.35
        g.link(tc.outputs["Object"], rgba(warp.inputs, "A", "VECTOR"))
        g.link(nz.outputs["Color"], rgba(warp.inputs, "B", "VECTOR"))
        vor = g.node("ShaderNodeTexVoronoi", Scale=env("STROKE", "6") if PAINTED else 2.2, Randomness=1.0)
        g.link(rgba(warp.outputs, "Result", "VECTOR"), vor.inputs["Vector"])
        bw = g.node("ShaderNodeRGBToBW")
        g.link(vor.outputs["Color"], bw.inputs[0])
        if PAINTED:
            # The sponge's strokes run through light and shadow alike, and its
            # ambient occlusion darkens the creases a painter would.
            col = g.mix(env("PAINT", "0.22"), col, bw.outputs[0], "OVERLAY")
            ao = g.node("ShaderNodeAmbientOcclusion", Distance=0.004)
            crease = g.node("ShaderNodeMapRange")
            g.link(ao.outputs["AO"], crease.inputs["Value"])
            crease.inputs["From Min"].default_value = 0.55
            crease.inputs["From Max"].default_value = 0.95
            col = g.mix(g.math("SUBTRACT", 1.0, crease.outputs["Result"], True), col, shadow, "MIX")
        else:
            col = g.mix(g.math("MULTIPLY", lit, 0.08), col, bw.outputs[0], "OVERLAY")

    mp = g.node("ShaderNodeMapping")
    g.link(tc.outputs["Window"], mp.inputs["Vector"])
    mp.inputs["Scale"].default_value = (env("DOTS", "60" if COMIC else "110"),) * 2 + (1,)
    rot = g.node("ShaderNodeVectorRotate", Angle=math.radians(45))
    rot.rotation_type = "Z_AXIS"
    g.link(mp.outputs[0], rot.inputs["Vector"])
    dv = g.node("ShaderNodeTexVoronoi", Randomness=0.0)
    g.link(rot.outputs[0], dv.inputs["Vector"])
    ink = g.mix(1.0, shadow, (0.45, 0.38, 0.5, 1), "MULTIPLY")
    if COMIC:
        # Dots carry the light side down to the terminator; the shadow is flat.
        span = g.math("DIVIDE", g.math("SUBTRACT", lum, thresh), thresh * 1.6)
        r = g.math("MULTIPLY", g.math("SUBTRACT", 1.0, span, True), 0.45)
        dot = g.math("MULTIPLY", g.math("LESS_THAN", dv.outputs["Distance"], r), lit)
        col = g.mix(g.math("MULTIPLY", dot, 0.9), col, shadow)
        if spots:
            black = g.math("LESS_THAN", lum, thresh * env("SPOT", "0.35"))
            col = g.mix(black, col, (0.012, 0.01, 0.014, 1))
    elif not PAINTED:
        r = g.math("MULTIPLY", g.math("SUBTRACT", 1.0, g.math("DIVIDE", lum, thresh * 1.7), True), 0.72)
        dot = g.math("MULTIPLY", g.math("LESS_THAN", dv.outputs["Distance"], r), g.math("SUBTRACT", 1.0, lit, True))
        col = g.mix(g.math("MULTIPLY", dot, 0.85), col, ink)

    if gloss:
        # A highlight cut to a hard shape from a glossy pass, as moportfolio's
        # MP_cartoon does it: the shapes a painter leaves on a wet surface.
        gl = g.node("ShaderNodeBsdfGlossy", Roughness=env("GLOSSROUGH", "0.25"))
        gs = g.node("ShaderNodeShaderToRGB")
        g.link(gl.outputs[0], gs.inputs[0])
        spot = g.math("GREATER_THAN", gs.outputs["Color"], env("GLOSSCUT", "0.75"))
        col = g.mix(g.math("MULTIPLY", spot, gloss), col, sheen or (1, 0.97, 0.92, 1))
    if PAINTED:
        # Haze lifts the lights and leaves the darks: a veil over black hair
        # turned it grey.
        bright = g.node("ShaderNodeRGBToBW")
        g.link(col, bright.inputs[0])
        veil = g.math("MULTIPLY", g.math("MULTIPLY", lit, bright.outputs[0]), env("HAZE", "0.14"))
        col = g.mix(veil, col, (1.0, 0.95, 0.88, 1))
    em = g.node("ShaderNodeEmission")
    g.link(col, em.inputs["Color"])
    surf = em.outputs[0]
    if alpha:
        a = g.image(alpha, data=True)
        ms = g.node("ShaderNodeMixShader")
        g.link(g.math("GREATER_THAN", a.outputs["Color"], cutoff), ms.inputs["Fac"])
        g.link(g.node("ShaderNodeBsdfTransparent").outputs[0], ms.inputs[1])
        g.link(surf, ms.inputs[2])
        surf = ms.outputs[0]
        m.surface_render_method = "DITHERED"
    g.link(surf, outn.inputs["Surface"])
    return m


def flat(name, color):
    m, g, outn = material(name)
    em = g.node("ShaderNodeEmission", Color=color)
    g.link(em.outputs[0], outn.inputs["Surface"])
    return m


# A DCC export copied beside the FBX wins; otherwise the maps the game keeps.
DCC_MAPS = os.environ.get("RENTEARTH_DCC") or next(
    (d for d in (os.path.join(src, "dcc", "Maps"), GIVEN.get("--maps", "")) if d and os.path.isdir(d)),
    "",
)
DCC_EYE = os.path.join(DCC_MAPS, "Eyes_Color.png")


def eye(name, image):
    """The DCC export's eye map is the whole eye, white, iris and pupil, and
    is drawn as it is. Without one, Unreal's material export gives an iris
    that fills the eye's UV, which its own shader masks by UV radius; plain
    Blender has no such mask, so it is rebuilt."""
    m, g, outn = material(name)
    if os.path.isfile(DCC_EYE):
        col = g.hsv(g.image(DCC_EYE).outputs["Color"], s=1.15, v=1.1)
        em = g.node("ShaderNodeEmission")
        g.link(col, em.inputs["Color"])
        g.link(em.outputs[0], outn.inputs["Surface"])
        return m
    R = env("IRIS", "0.24")
    uv = g.node("ShaderNodeTexCoord").outputs["UV"]
    sub = g.node("ShaderNodeVectorMath")
    sub.operation = "SUBTRACT"
    sub.inputs[1].default_value = (0.5, 0.5, 0)
    g.link(uv, sub.inputs[0])
    ln = g.node("ShaderNodeVectorMath")
    ln.operation = "LENGTH"
    g.link(sub.outputs[0], ln.inputs[0])
    sc = g.node("ShaderNodeVectorMath")
    sc.operation = "SCALE"
    sc.inputs["Scale"].default_value = 0.5 / R
    g.link(sub.outputs[0], sc.inputs[0])
    add = g.node("ShaderNodeVectorMath")
    add.operation = "ADD"
    add.inputs[1].default_value = (0.5, 0.5, 0)
    g.link(sc.outputs[0], add.inputs[0])
    iris = g.hsv(g.image(os.path.join(tex_dir, image), add.outputs[0]).outputs["Color"], s=1.6, v=2.6)
    d = ln.outputs["Value"]
    col = g.mix(g.math("LESS_THAN", d, R), (0.97, 0.96, 0.98, 1), (0.03, 0.02, 0.02, 1))
    col = g.mix(g.math("LESS_THAN", d, R - 0.025), col, iris)
    hl = g.node("ShaderNodeVectorMath")
    hl.operation = "DISTANCE"
    hl.inputs[1].default_value = (0.43, 0.58, 0)
    g.link(uv, hl.inputs[0])
    col = g.mix(g.math("LESS_THAN", hl.outputs["Value"], 0.045), col, (1, 1, 1, 1))
    em = g.node("ShaderNodeEmission")
    g.link(col, em.inputs["Color"])
    g.link(em.outputs[0], outn.inputs["Surface"])
    return m


INK = (0.0, 0.0, 0.0, 1) if COMIC else (0.09, 0.05, 0.04, 1)
OUTLINE = flat("outline", INK)
OUTLINE.use_backface_culling = True
LINE = env("LINE", "0.22" if COMIC else "0.26")

SKIN = (0.96, 0.78, 0.64, 1)
by_slot = {
    # One flat white let the gums and tongue read as teeth whenever the mouth
    # opened. Enamel is near grey and flesh is red, so the texture's green
    # against its red tells them apart where saturation could not: in linear
    # light a yellowed tooth is as saturated as the tongue.
    "teeth": shaded("teeth", (0.95, 0.93, 0.88, 1), image=slot_texture("teeth"), split=(0.5, (0.95, 0.93, 0.88, 1), (0.62, 0.14, 0.17, 1)), gloss=GLOSS * 0.5),
    "eyeLeft": eye("eyeL", slot_texture("eyeLeft")),
    "eyeRight": eye("eyeR", slot_texture("eyeRight")),
    "eyelashes": flat("lash", (0.0, 0.0, 0.0, 1)),
    "skin": shaded("skin", SKIN, image=slot_texture("head_LOD1") or slot_texture("head_"), detail=0.3, val=1.4, gloss=GLOSS * 0.45),
}
hidden = ("saliva", "eyeshell", "eyeEdge", "cartilage")
# Comic inks the lid's own edge instead: lash cards drawn solid came out as
# black blocks.
if COMIC:
    hidden += ("eyelashes",)

face.data.materials.append(None)
drop = set()
for i, m in enumerate(face.data.materials):
    n = m.name if m else ""
    if i == len(face.data.materials) - 1:
        face.data.materials[i] = OUTLINE
        continue
    if n.startswith(hidden):
        drop.add(i)
    key = next((k for k in by_slot if n.startswith(k)), "skin")
    face.data.materials[i] = by_slot[key]
bm = bmesh.new()
bm.from_mesh(face.data)
bmesh.ops.delete(bm, geom=[f for f in bm.faces if f.material_index in drop], context="FACES")
bm.to_mesh(face.data)
bm.free()
for p in face.data.polygons:
    p.use_smooth = True


def outline(obj, slot):
    if PAINTED:
        return
    # Inverted hull: robust on the skin where Freestyle alone breaks up.
    mod = obj.modifiers.new("outline", "SOLIDIFY")
    mod.thickness = LINE / obj.matrix_world.to_scale().x / 100
    mod.offset, mod.use_flip_normals, mod.use_rim, mod.material_offset = 1.0, True, False, slot


outline(face, len(face.data.materials) - 1)

mw = arm.matrix_world
rest = {b.name: mw @ b.matrix_local for b in arm.data.bones}

# The face's open edges near the eyes and mouth are its lids and lips, which
# a letterer inks; the rest of its open edge is where it meets the body, and
# inked, it drew a line round the neck. Only the former are marked.
_marks = [rest[n].to_translation() for n in ("FACIAL_L_Eye", "FACIAL_R_Eye", "FACIAL_C_LipUpper", "FACIAL_C_LipLower")]
_to_world = face.matrix_world
_bm = bmesh.new()
_bm.from_mesh(face.data)
_marked = set()
for e in _bm.edges:
    if e.is_boundary:
        mid = _to_world @ ((e.verts[0].co + e.verts[1].co) / 2)
        if min((mid - m).length for m in _marks) < env("LIDREACH", "0.035"):
            _marked.add(e.index)
_bm.free()
# Blender 5 keeps Freestyle's edge marks as an edge attribute.
_flag = face.data.attributes.get("freestyle_edge") or face.data.attributes.new("freestyle_edge", "BOOLEAN", "EDGE")
for i in range(len(face.data.edges)):
    _flag.data[i].value = i in _marked
pos = lambda n: rest[n].to_translation()
eye_c = {s: pos(f"FACIAL_{s}_Eye") for s in "LR"}
LID = env("LID", "0.003")


def target(name):
    m = rest[name]
    hit = re.match(r"FACIAL_([LR])_(12IPV_)?(Eye|Eyelid|Eyelash|Eyesack|Pupil)", name)
    if not hit or not EYES:
        return m
    c = eye_c[hit.group(1)] + Vector((0, 0, -0.002))
    k = Vector(1 + (x - 1) * EYES for x in (1.45, 1.0, 1.7))
    p = m.to_translation() - c
    p = c + Vector((p.x * k.x, p.y * k.y, p.z * k.z))
    if re.search(r"(EyelidUpper|EyelashesUpper|EyesackUpper)", name):
        p += Vector((0, 0, LID * EYES))
    s = 1.0 + 0.45 * EYES
    return Matrix.Translation(p) @ m.to_quaternion().to_matrix().to_4x4() @ Matrix.Diagonal(m.to_scale() * s).to_4x4()


# RigLogic, which turns the face's controls into bone motion, does not run
# outside Unreal, so a smile is posed on the bones directly, metres in world
# space with +x the character's left and -y forward.
SMILE_MOVES = [
    (r"(12IPV_)?LipCorner", (0.007, 0.008, 0.011)),
    (r"(12IPV_)?Lip(Upper|Lower)Outer(Skin)?", (0.004, 0.004, 0.006)),
    (r"(12IPV_)?Lip(Upper|Lower)(Skin)?", (0.0015, 0.001, 0.002)),
    (r"(12IPV_)?Nasolabial(Bulge|Furrow|B|F)", (0.004, -0.001, 0.005)),
    (r"(12IPV_)?Cheek(Inner|Outer|Lower|L|Outer)", (0.002, -0.002, 0.005)),
    (r"(EyesackLower|EyelidLower[AB]?)", (0.0, -0.0005, 0.0025)),
]


def smiled(name, m):
    hit = re.match(r"FACIAL_([LR])_(.*)", name)
    if not hit or not SMILE:
        return m
    for rx, (x, y, z) in SMILE_MOVES:
        if re.fullmatch(rx + r"\d*", hit.group(2)):
            side = 1 if hit.group(1) == "L" else -1
            return Matrix.Translation(Vector((x * side, y, z)) * SMILE) @ m
    return m


def depth(b):
    d = 0
    while b.parent:
        b, d = b.parent, d + 1
    return d


def expressed(name, m):
    move = MOTION.get(name)
    if not move:
        return m
    spin = Matrix([move["r"][0:3], move["r"][3:6], move["r"][6:9]])
    gain = FACEGAIN * PUSH
    if move["t"][2] < 0 and LIDS.search(name):
        gain = min(gain, 1.0)
    elif move["t"][2] < 0 and BROW.search(name):
        gain = min(gain, LOOK.get("brow", gain))
    if gain != 1.0:
        axis, angle = spin.to_quaternion().to_axis_angle()
        spin = Matrix.Rotation(angle * gain, 3, axis)
    place = m.to_translation() + Vector(move["t"]) * gain
    loc, turn, size = m.decompose()
    return Matrix.Translation(place) @ (spin @ turn.to_matrix()).to_4x4() @ Matrix.Diagonal(size).to_4x4()


levels = {}
for b in arm.pose.bones:
    if b.name.startswith("FACIAL"):
        levels.setdefault(depth(b.bone), []).append(b)
inv = mw.inverted()


def pose():
    # Face bones are placed in the world as the head stood at rest; carried
    # by however far the head has moved since, they stay on it once a body
    # pose has turned it.
    bpy.context.view_layer.update()
    carry = (mw @ arm.pose.bones["head"].matrix) @ (mw @ arm.data.bones["head"].matrix_local).inverted()
    # Parents first: a pose matrix is set against its parent's current pose.
    for d in sorted(levels):
        for b in levels[d]:
            b.matrix = inv @ carry @ expressed(b.name, smiled(b.name, target(b.name)))
        bpy.context.view_layer.update()


# Sprites are framed on a still face, so every expression lands on the same
# pixels and a sprite swap does not jump.
if SPRITES:
    MOTION = {}
pose()

# Each turn a posture asks for, shared down the bones it bends: (bones,
# share of the turn each takes).
BENDS = {
    "lean": ("X", {"spine_01": 0.1, "spine_02": 0.25, "spine_03": 0.3, "spine_04": 0.25, "spine_05": 0.1}),
    "sway": ("Y", {"spine_01": 0.1, "spine_02": 0.25, "spine_03": 0.3, "spine_04": 0.25, "spine_05": 0.1}),
    "twist": ("Z", {"spine_01": 0.1, "spine_02": 0.25, "spine_03": 0.3, "spine_04": 0.25, "spine_05": 0.1}),
    "nod": ("X", {"neck_01": 0.25, "neck_02": 0.25, "head": 0.5}),
    "tilt": ("Y", {"neck_01": 0.25, "neck_02": 0.25, "head": 0.5}),
    "turn": ("Z", {"neck_01": 0.25, "neck_02": 0.25, "head": 0.5}),
}
STOOD = {}


def posture(name):
    """Bends the body from how the idle stands it, in degrees: lean forward,
    sway and tilt to the character's own left, twist and turn to their left,
    nod down, shrug both shoulders up."""
    if not POSTURES or (not OUTFIT and SHOT != "body"):
        return
    # Each render plays the idle again, which stood the body back up: it is
    # left as the idle has it now, and the idle let go of.
    if rig.animation_data:
        rig.animation_data_clear()
    how = POSTURES.get(name, {})
    used = [b for _, shares in BENDS.values() for b in shares] + ["clavicle_l", "clavicle_r"]
    for bone in dict.fromkeys(used):
        STOOD.setdefault(bone, rig.pose.bones[bone].matrix_basis.copy())
        rig.pose.bones[bone].matrix_basis = STOOD[bone]
    bpy.context.view_layer.update()
    turns = {}
    for kind, (axis, shares) in BENDS.items():
        for bone, share in shares.items():
            if how.get(kind):
                turns.setdefault(bone, []).append((axis, how[kind] * share))
    for side, bone in ((1.0, "clavicle_l"), (-1.0, "clavicle_r")):
        if how.get("shrug"):
            turns[bone] = [("Y", -side * how["shrug"])]
    world = rig.matrix_world
    for bone in sorted(turns, key=lambda b: depth(rig.data.bones[b])):
        b = rig.pose.bones[bone]
        at = world @ b.matrix
        place = Matrix.Translation(at.to_translation())
        for axis, degrees in turns[bone]:
            at = place @ Matrix.Rotation(math.radians(degrees), 4, axis) @ place.inverted() @ at
        b.matrix = world.inverted() @ at
        bpy.context.view_layer.update()


if os.environ.get("RENTEARTH_HAIR_COLOR"):
    hair = [float(v) for v in os.environ["RENTEARTH_HAIR_COLOR"].split(",")]
else:
    hair = LOOK.get("hair", [0.035, 0.022, 0.015])
# The game lights and tonemaps that colour to near black; drawn shadeless it
# reads brown, so it is drawn where the game lands.
HAIR = tuple(c * env("HAIRVAL", "0.45") for c in hair) + (1,)
SHEEN = (0.006, 0.006, 0.007, 1)
HAIR_SHINE = (0.09, 0.085, 0.09, 1)
STRAND = tuple(c * env("STRANDLIFT", "2.0") for c in HAIR[:3]) + (1,)
inked = [face]
# Hair is inked round its outline only: its creases drew stray scratches.
hair_inked = []


def hang(o):
    world = o.matrix_world.copy()
    o.parent, o.parent_type = arm, "OBJECT"
    o.matrix_world = world
    skin = o.modifiers.new("skin", "ARMATURE")
    skin.object = arm
    o.modifiers.move(len(o.modifiers) - 1, 0)


def ride(o, scalp=False):
    """Hair takes the weights of the skin nearest it, so brows lift with the
    brow, the beard follows the jaw and the mouth, and the body's head carries
    all of it. What grows on the scalp hangs on the head alone: riding the
    forehead, the whole of it shifts with every face."""
    from mathutils.bvhtree import BVHTree

    if scalp:
        o.vertex_groups.clear()
        o.vertex_groups.new(name="head").add(range(len(o.data.vertices)), 1.0, "REPLACE")
        hang(o)
        return
    tree = BVHTree.FromPolygons([v.co for v in face.data.vertices], [p.vertices for p in face.data.polygons])
    to_face = face.matrix_world.inverted() @ o.matrix_world
    names = {g.index: g.name for g in face.vertex_groups}
    groups = {}
    for v in o.data.vertices:
        hit, _, poly, _ = tree.find_nearest(to_face @ v.co)
        if hit is None:
            continue
        near = min(face.data.polygons[poly].vertices, key=lambda i: (face.data.vertices[i].co - hit).length)
        for g in face.data.vertices[near].groups:
            name = names[g.group]
            if name not in groups:
                groups[name] = o.vertex_groups.get(name) or o.vertex_groups.new(name=name)
            groups[name].add([v.index], g.weight, "REPLACE")
    hang(o)


def crumbs(mesh, keep=0.02):
    bm = bmesh.new()
    bm.from_mesh(mesh)
    seen, islands = set(), []
    for v in bm.verts:
        if v in seen:
            continue
        stack, part = [v], []
        seen.add(v)
        while stack:
            x = stack.pop()
            part.append(x)
            for e in x.link_edges:
                y = e.other_vert(x)
                if y not in seen:
                    seen.add(y)
                    stack.append(y)
        islands.append(part)
    biggest = max(len(i) for i in islands)
    bmesh.ops.delete(bm, geom=[v for i in islands if len(i) < biggest * keep for v in i], context="VERTS")
    bm.to_mesh(mesh)
    bm.free()


grooms = json.load(open(os.path.join(hair_dir, "hair.json"))) if os.path.isfile(os.path.join(hair_dir, "hair.json")) else {}
for name, groom in grooms.items():
    if not BEARD and name in ("beard", "mustache"):
        continue
    if name == "hair" and any(p.get("hides_hair") for p in PIECES):
        continue
    before = set(bpy.data.objects)
    bpy.ops.import_scene.fbx(filepath=os.path.join(hair_dir, groom["mesh"]), **FBX)
    new = [o for o in bpy.data.objects if o not in before]
    for o in [o for o in new if o.type != "MESH" or o.name.upper().startswith("UCX_")]:
        new.remove(o)
        bpy.data.objects.remove(o, do_unlink=True)
    cards = max(new, key=lambda o: len(o.data.vertices))
    for o in new:
        if o is not cards:
            bpy.data.objects.remove(o, do_unlink=True)
    atlas = next((t for t in groom["textures"] if "Attribute" in t), None)
    alpha = os.path.join(hair_dir, atlas) if atlas else None
    strand = shaded(f"strand_{name}", STRAND, alpha=alpha, cutoff=env("STRANDCUT", "0.22"), thresh=0.16, lift=SHEEN, gloss=GLOSS * 0.8, sheen=HAIR_SHINE)
    brows = name == "eyebrows"
    # Cards become one mass: hair drawn as a shape, the cards over it as strands.
    strands = cards.copy()
    strands.data = cards.data.copy()
    bpy.context.scene.collection.objects.link(strands)
    strands.data.materials.clear()
    strands.data.materials.append(strand)
    mass = cards
    mass.data.materials.clear()
    mass.data.materials.append(shaded(f"mass_{name}", HAIR, thresh=0.16, lift=SHEEN, gloss=GLOSS * 0.7, sheen=HAIR_SHINE))
    mass.data.materials.append(OUTLINE)
    rm = mass.modifiers.new("mass", "REMESH")
    # Brows are thin: at the scalp's voxel they broke up, and drawn as cards
    # their square ends showed; a finer voxel keeps them whole and clean.
    voxel = env("BROWVOXEL", "0.12") if brows else env("VOXEL", "0.3")
    rm.mode, rm.voxel_size, rm.adaptivity = "VOXEL", voxel / mass.matrix_world.to_scale().x / 100, 0.0
    sm = mass.modifiers.new("soft", "SMOOTH")
    sm.factor, sm.iterations = 1.0, int(env("HAIRSMOOTH", "4")) + (2 if brows else 0)
    solid = bpy.data.meshes.new_from_object(mass.evaluated_get(bpy.context.evaluated_depsgraph_get()))
    mass.modifiers.clear()
    mass.data = solid
    crumbs(solid)
    for p in solid.polygons:
        p.use_smooth = True
    # A shell round a brow reads as a heavy black ring; the traced edge is
    # enough.
    if not brows:
        outline(mass, 1)
    inked.append(mass)
    hair_inked.append(mass)
    for o in (mass, strands):
        ride(o, scalp=name == "hair")

sc = bpy.context.scene
if SHOT == "body" or OUTFIT:
    before = set(bpy.data.objects)
    first = CLIPS[0] if ANIM else "idle"
    bpy.ops.import_scene.fbx(filepath=os.path.join(src, f"{first}.fbx"), **dict(FBX, use_anim=True))
    new = [o for o in bpy.data.objects if o not in before]
    rig = next(o for o in new if o.type == "ARMATURE")
    body = max((o for o in new if o.type == "MESH"), key=lambda o: len(o.data.vertices))
    for o in new:
        if o not in (rig, body):
            bpy.data.objects.remove(o, do_unlink=True)
    sc.frame_set(int(env("POSEFRAME", "1")))
    body.data.materials.clear()
    body.data.materials.append(shaded("body", SKIN, image=slot_texture("body_"), detail=0.5, val=1.4, gloss=GLOSS * 0.35))
    body.data.materials.append(OUTLINE)
    for p in body.data.polygons:
        p.use_smooth = True
    outline(body, 1)
    inked.append(body)
    if set(WORN) >= set(SLOTS[1:]) or (SHOT != "body" and "torso" in WORN):
        body.hide_render = True
        inked.remove(body)
    elif WORN:
        # As gear.rs cuts it: a face whose every corner hangs most on a bone
        # that is covered.
        covered = {bone for piece in PIECES for bone in piece.get("covers", [])}
        names = {g.index: g.name for g in body.vertex_groups}
        under = {v.index for v in body.data.vertices if v.groups and names[max(v.groups, key=lambda g: g.weight).group] in covered}
        bm = bmesh.new()
        bm.from_mesh(body.data)
        bmesh.ops.delete(bm, geom=[f for f in bm.faces if all(v.index in under for v in f.verts)], context="FACES")
        bm.to_mesh(body.data)
        bm.free()
    # The face rig rides the body's own neck and head, so the face sits where
    # the idle puts the body's head.
    shared = {b.name for b in rig.data.bones}
    for b in arm.pose.bones:
        if not b.name.startswith("FACIAL") and b.name in shared:
            c = b.constraints.new("COPY_TRANSFORMS")
            c.target, c.subtarget = rig, b.name
    bpy.context.view_layer.update()

SEQUENCE = []
if ANIM:
    def clip_action(obj):
        a = obj.animation_data
        return (a.action, getattr(a, "action_slot", None))

    loaded = {CLIPS[0]: clip_action(rig)}
    for name in CLIPS[1:]:
        if name in loaded:
            continue
        before = set(bpy.data.objects)
        bpy.ops.import_scene.fbx(filepath=os.path.join(src, f"{name}.fbx"), **dict(FBX, use_anim=True))
        new = [o for o in bpy.data.objects if o not in before]
        loaded[name] = clip_action(next(o for o in new if o.type == "ARMATURE"))
        for o in new:
            bpy.data.objects.remove(o, do_unlink=True)
    for at, spec in enumerate(ANIM):
        name, _, span = spec.partition(":")
        action, slot = loaded[name]
        first_f, last_f = (int(round(f)) for f in action.frame_range)
        if span:
            first_f, last_f = (int(v) for v in span.split("-"))
        step = 1 if last_f >= first_f else -1
        frames = list(range(first_f, last_f + step, step))
        if at == 0:
            frames = [first_f] * int(env("HOLD", "0")) + frames
        SEQUENCE += [[action, slot, f, 0.0, at] for f in frames]
    if env("ARC", "0") and "jump" in CLIPS:
        jump = CLIPS.index("jump")
        flight = [i for i, step in enumerate(SEQUENCE) if step[4] == jump][int(env("TAKEOFF", "6")) :]
        for k, i in enumerate(flight):
            t = (k + 1) / (len(flight) + 1)
            SEQUENCE[i][3] = env("ARC", "0") * 4 * t * (1 - t)
    SEQUENCE = [tuple(step[:4]) for step in SEQUENCE]


def play(action, slot, frame, lift=0.0):
    rig.location.z = lift
    rig.animation_data.action = action
    if slot is not None and hasattr(rig.animation_data, "action_slot"):
        rig.animation_data.action_slot = slot
    sc.frame_set(frame)
    bpy.context.view_layer.update()


if SEQUENCE:
    # Framed on the motion's highest head, so the top of a jump stays in.
    highest = -math.inf
    for step in SEQUENCE:
        play(*step)
        highest = max(highest, (rig.matrix_world @ rig.pose.bones["head"].matrix).to_translation().z)
    play(*SEQUENCE[0])
if OUTFIT:
    before = set(bpy.data.objects)
    for piece in PIECES:
        bpy.ops.import_scene.gltf(filepath=os.path.join(GEAR_DIR, piece["file"]))
    # An image that was not found draws magenta and says nothing.
    missing = sorted({i.filepath or i.name for i in bpy.data.images if i.source == "FILE" and not i.has_data and not min(i.size)})
    if missing:
        sys.exit(f"portrait: {OUTFIT} has maps that do not read, git-lfs pointers perhaps: {missing}")
    new = [o for o in bpy.data.objects if o not in before]
    # A piece holds each of its LODs; laid over each other they are inked as
    # one scribble.
    for o in [o for o in new if re.search(r"\.lod[1-9]\d*$", o.name)]:
        new.remove(o)
        bpy.data.objects.remove(o, do_unlink=True)
    for o in new:
        if o.type != "MESH" or not o.vertex_groups:
            continue
        # Weighted by bone name to the body it was fitted to, it moves with
        # the rig that stands this body up, as the game binds it by name.
        world = o.matrix_world.copy()
        o.parent = None
        o.matrix_world = world
        for mod in o.modifiers:
            if mod.type == "ARMATURE":
                mod.object = rig
        mats = []
        for m in o.data.materials:
            picture = next(
                (
                    n.image
                    for n in (m.node_tree.nodes if m and m.use_nodes else [])
                    if n.type == "TEX_IMAGE" and n.image and "base" in n.image.name.lower().replace("_", "")
                ),
                None,
            )
            occlusion = next(
                (
                    n.image
                    for n in (m.node_tree.nodes if m and m.use_nodes else [])
                    if n.type == "TEX_IMAGE" and n.image and ("ao" in n.image.name.lower() or "occlusion" in n.image.name.lower())
                ),
                None,
            )
            # Gear is near black: lifted by a curve rather than a gain, and
            # left without the comic's solid-black spotting, or its straps,
            # seams and pouches go under with the shadow.
            mats.append(
                shaded(
                    f"worn_{m.name if m else o.name}",
                    (0.5, 0.5, 0.5, 1),
                    picture=picture,
                    val=env("WORNVAL", "1.1"),
                    gamma=env("WORNGAMMA", "0.65"),
                    spots=False,
                    occlusion=occlusion,
                    shade=env("WORNSHADE", "0.75"),
                    gloss=GLOSS * 0.5,
                )
            )
        o.data.materials.clear()
        for m in mats:
            o.data.materials.append(m)
        o.data.materials.append(OUTLINE)
        for poly in o.data.polygons:
            poly.use_smooth = True
        outline(o, len(mats))
        inked.append(o)
    for o in new:
        if o.type != "MESH" or not o.vertex_groups:
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.context.view_layer.update()
    print("portrait: wears", sorted(WORN) or "nothing")
root = (arm.matrix_world @ arm.pose.bones["FACIAL_C_FacialRoot"].matrix).to_translation()
eyes_now = [(arm.matrix_world @ arm.pose.bones[f"FACIAL_{s}_Eye"].matrix).to_translation() for s in "LR"]
head = Vector((root.x, (eyes_now[0].y + root.y) / 2, (eyes_now[0].z + eyes_now[1].z) / 2 - 0.02))
cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam"))
sc.collection.objects.link(cam)
yaw = math.radians(env("YAW", "22"))
if SHOT == "body":
    # A helmet stands well clear of the hair it replaces.
    top = head.z + (0.24 if OUTFIT else 0.14)
    if SEQUENCE:
        top = max(top, highest + 0.14 + (0.24 if OUTFIT else 0.14))
    aim_at = Vector((head.x, head.y + 0.05, top / 2 - 0.03))
    cam.data.lens = 50
    dist = (top / 2 * 1.22) / math.tan(math.atan(18 / 50))
    cam.location = aim_at + Vector((math.sin(yaw) * dist, -math.cos(yaw) * dist, 0.0))
else:
    aim_at = head
    cam.data.lens = 85
    back = env("BACK", "1.2" if OUTFIT else "0.95")
    aim_at = head + Vector((0, 0, 0.04 if OUTFIT else 0.0))
    cam.location = aim_at + Vector((math.sin(yaw) * back, -math.cos(yaw) * back, 0.03))
aim = bpy.data.objects.new("aim", None)
sc.collection.objects.link(aim)
aim.location = aim_at
track = cam.constraints.new("TRACK_TO")
track.target, track.track_axis, track.up_axis = aim, "TRACK_NEGATIVE_Z", "UP_Y"
sc.camera = cam

sun = bpy.data.objects.new("key", bpy.data.lights.new("key", "SUN"))
sc.collection.objects.link(sun)
sun.data.energy = env("SUN", "2.0")
# Card shadows fall across the whole face; the drawn shadow is the key's own.
sun.data.use_shadow = False
# Comic wants a real shadow side to spot blacks and dots into.
key = Vector((1.0, -0.45, 0.55)) if COMIC or PAINTED else Vector((0.75, -1.0, 0.6))
sun.rotation_euler = (-key).to_track_quat("-Z", "Y").to_euler()

w = bpy.data.worlds.new("w")
sc.world = w
w.use_nodes = True
g = Graph(w.node_tree)
bg = w.node_tree.nodes["Background"]
dark = g.node("ShaderNodeBackground", Color=(0.05, 0.05, 0.07, 1))
mx = g.node("ShaderNodeMixShader")
g.link(g.node("ShaderNodeLightPath").outputs["Is Camera Ray"], mx.inputs[0])
g.link(dark.outputs[0], mx.inputs[1])
g.link(bg.outputs[0], mx.inputs[2])
g.link(mx.outputs[0], w.node_tree.nodes["World Output"].inputs[0])
win = g.node("ShaderNodeTexCoord").outputs["Window"]
if COMIC:
    mp = g.node("ShaderNodeMapping")
    mp.inputs["Scale"].default_value = (36, 36, 1)
    g.link(win, mp.inputs["Vector"])
    dots = g.node("ShaderNodeTexVoronoi", Randomness=0.0)
    g.link(mp.outputs[0], dots.inputs["Vector"])
    sep = g.node("ShaderNodeSeparateXYZ")
    g.link(win, sep.inputs[0])
    r = g.math("MULTIPLY", g.math("ADD", sep.outputs["X"], sep.outputs["Y"]), 0.36)
    col = g.mix(g.math("LESS_THAN", dots.outputs["Distance"], r), (0.99, 0.86, 0.38, 1), (0.95, 0.52, 0.22, 1))
else:
    nz = g.node("ShaderNodeTexNoise", Scale=2.5, Detail=6.0)
    g.link(win, nz.inputs["Vector"])
    ramp = g.node("ShaderNodeValToRGB")
    els = ramp.color_ramp.elements
    els[0].position, els[1].position = 0.42, 0.62
    if PAINTED:
        els[0].color, els[1].color = (0.86, 0.66, 0.47, 1), (0.96, 0.86, 0.72, 1)
    else:
        els[0].color, els[1].color = (0.97, 0.92, 0.80, 1), (0.72, 0.84, 0.93, 1)
    g.link(nz.outputs["Fac"], ramp.inputs["Fac"])
    col = ramp.outputs["Color"]
g.link(col, bg.inputs["Color"])

if COMIC:
    sc.render.use_freestyle = not DRAFT
    sc.render.line_thickness_mode = "ABSOLUTE"
    sc.render.line_thickness = env("PEN", "1.2") * SS
    fs = sc.view_layers[0].freestyle_settings
    fs.crease_angle = math.radians(env("CREASE", "128"))
    for at, (label, members, crease, border) in enumerate(
        (
            # The face's open edges are its lids and lips, inked as a letterer
            # would draw them.
            ("ink", [o for o in inked if o not in hair_inked], True, "mark"),
            ("hair", hair_inked, False, False),
        )
    ):
        group = bpy.data.collections.new(label)
        sc.collection.children.link(group)
        for o in members:
            group.objects.link(o)
        ls = fs.linesets[at] if at < len(fs.linesets) else fs.linesets.new(label)
        ls.select_by_collection, ls.collection = True, group
        ls.select_silhouette, ls.select_crease, ls.select_border = True, crease, False
        ls.select_edge_mark = border == "mark"
        ls.linestyle = ls.linestyle or bpy.data.linestyles.new(label)
        ls.linestyle.color = INK[:3]
        ls.linestyle.thickness = env("PEN", "1.2") * SS

if PAINTED:
    # The highlights bloom, as on a lit, slightly hazy plate.
    try:
        comp = bpy.data.node_groups.new("bloom", "CompositorNodeTree")
        comp.interface.new_socket("Image", in_out="OUTPUT", socket_type="NodeSocketColor")
        layers = comp.nodes.new("CompositorNodeRLayers")
        glare = comp.nodes.new("CompositorNodeGlare")
        out_node = comp.nodes.new("NodeGroupOutput")
        for key, value in (("Type", "Bloom"), ("Quality", "High")):
            if key in glare.inputs:
                glare.inputs[key].default_value = value
        if hasattr(glare, "glare_type"):
            glare.glare_type = "BLOOM"
        for key, value in (("Threshold", 0.85), ("Strength", 0.35), ("Size", 0.5)):
            if key in glare.inputs:
                glare.inputs[key].default_value = value
        comp.links.new(layers.outputs["Image"], glare.inputs["Image"])
        comp.links.new(glare.outputs["Image"], out_node.inputs[0])
        sc.compositing_node_group = comp
    except (AttributeError, KeyError, TypeError) as why:
        print("portrait: no bloom:", why)
sc.render.engine = "BLENDER_EEVEE"
sc.view_settings.view_transform = "Standard"
OUT_H = int(env("SIZE", "1024"))
OUT_W = int(OUT_H * env("ASPECT", "0.5")) if SHOT == "body" else OUT_H
sc.render.film_transparent = not BACKDROP or bool(SPRITES or SEQUENCE)
sc.render.resolution_x, sc.render.resolution_y = OUT_W * SS, OUT_H * SS


def shoot(path):
    """Renders at SS times the size and averages it down: ink lines and
    outlines step at the size they are drawn, and come out smooth shrunk."""
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)
    if SS == 1:
        return
    import numpy

    img = bpy.data.images.load(path)
    big = numpy.empty(img.size[0] * img.size[1] * 4, dtype=numpy.float32)
    img.pixels.foreach_get(big)
    bpy.data.images.remove(img)
    big = big.reshape(OUT_H, SS, OUT_W, SS, 4)
    alpha = big[..., 3:].sum(axis=(1, 3))
    colour = (big[..., :3] * big[..., 3:]).sum(axis=(1, 3)) / numpy.maximum(alpha, 1e-6)
    small = numpy.concatenate([colour, alpha / (SS * SS)], axis=-1)
    out_img = bpy.data.images.new("shot", OUT_W, OUT_H, alpha=True)
    out_img.pixels.foreach_set(small.astype(numpy.float32).ravel())
    out_img.filepath_raw, out_img.file_format = path, "PNG"
    out_img.save()
    bpy.data.images.remove(out_img)
sc.eevee.taa_render_samples = 32

if not SPRITES and not SEQUENCE:
    shoot(out)
    print("portrait:", STYLE, SHOT, f"smile={SMILE}", f"expression={EXPRESSION or '-'}", "beard" if BEARD else "clean", out)
    sys.exit(0)

from bpy_extras.object_utils import world_to_camera_view  # noqa: E402

W, H = OUT_W, OUT_H


def bone(name):
    return (arm.matrix_world @ arm.pose.bones[name].matrix).to_translation()


def opaque_rows(path, x, half):
    """The first and last rows the drawing covers within half a band of x:
    where the sprite's ink starts and ends, which geometry cannot say once
    outlines, cards and alpha have had their way."""
    import numpy

    img = bpy.data.images.load(path)
    w, h = img.size
    alpha = numpy.empty(w * h * 4, dtype=numpy.float32)
    img.pixels.foreach_get(alpha)
    bpy.data.images.remove(img)
    alpha = alpha[3::4].reshape(h, w)[::-1]
    lo, hi = max(0, int(x - half)), min(w, int(x + half))
    rows = numpy.nonzero((alpha[:, lo:hi] > 0.5).any(axis=1))[0]
    return (int(rows[0]), int(rows[-1])) if len(rows) else (0, h - 1)


def pixel(at):
    """Where a world point lands in the sprite, in pixels from its top left."""
    v = world_to_camera_view(sc, cam, at)
    return [round(v.x * W, 1), round((1 - v.y) * H, 1)]


def anchors(path):
    eyes = pixel((bone("FACIAL_L_Eye") + bone("FACIAL_R_Eye")) / 2)
    marks = {
        "eyes": eyes,
        "mouth": pixel((bone("FACIAL_C_LipUpper") + bone("FACIAL_C_LipLower")) / 2),
        "chin": pixel(bone("FACIAL_C_Chin")),
    }
    top, _ = opaque_rows(path, eyes[0], W * (0.18 if SHOT != "body" else 0.08))
    marks["head_top"] = [eyes[0], float(top)]
    if SHOT == "body":
        _, bottom = opaque_rows(path, W / 2, W / 2)
        marks["feet"] = [eyes[0], float(bottom)]
    return marks


def near(left, top, right, bottom):
    """Every mesh's faces that lie outside are deleted, where they are now."""
    shells = [m for o in sc.objects if o.type == "MESH" for m in o.modifiers if m.type == "SOLIDIFY"]
    for m in shells:
        m.show_viewport = False
    bpy.context.view_layer.update()
    graph = bpy.context.evaluated_depsgraph_get()
    for o in [o for o in sc.objects if o.type == "MESH" and not o.hide_render]:
        stood = o.evaluated_get(graph).data
        if len(stood.vertices) != len(o.data.vertices):
            sys.exit(f"portrait: {o.name} cannot be cut: its modifiers change what it is made of")
        seen = []
        for v in stood.vertices:
            at = world_to_camera_view(sc, cam, o.matrix_world @ v.co)
            seen.append(left <= at.x <= right and top <= 1 - at.y <= bottom)
        bm = bmesh.new()
        bm.from_mesh(o.data)
        bmesh.ops.delete(bm, geom=[f for f in bm.faces if not any(seen[v.index] for v in f.verts)], context="FACES")
        bm.to_mesh(o.data)
        bm.free()
    for m in shells:
        m.show_viewport = True
    bpy.context.view_layer.update()


os.makedirs(out, exist_ok=True)
if os.environ.get("NEAR"):
    near(*(float(v) for v in os.environ["NEAR"].split(",")))
if SEQUENCE:
    # The clips were made at 30 frames a second.
    sc.render.fps = int(env("FPS", "30"))
    track = []
    k, n = (int(v) for v in os.environ.get("SLICE", "0/1").split("/"))
    for at, step in enumerate(SEQUENCE):
        if at % n != k:
            continue
        play(*step)
        frame = step[2]
        pose()
        path = os.path.join(out, f"f{at:04d}.png")
        shoot(path)
        track.append({"index": at, "file": os.path.basename(path), "anchors": anchors(path)})
        print("frame:", at, frame)
    name = "frames.json" if n == 1 else f"frames.{k}.json"
    with open(os.path.join(out, name), "w") as f:
        json.dump({"size": [W, H], "fps": sc.render.fps, "count": len(SEQUENCE), "frames": track}, f, indent=1)
    print("portrait: frames", len(track), out)
    sys.exit(0)
names = list(PRESETS) if SPRITES == "all" else [n.strip() for n in SPRITES.split(",") if n.strip()]
sheet = {
    "character": os.path.basename(os.path.normpath(src)),
    "style": STYLE,
    "shot": SHOT,
    "beard": BEARD,
    "size": [W, H],
    "sprites": {},
}
for name in names:
    MOTION = PRESETS[name]
    PUSH = POSTURES.get(name, {}).get("gain", 1.0)
    posture(name)
    pose()
    shoot(os.path.join(out, f"{name}.png"))
    sheet["sprites"][name] = {"file": f"{name}.png", "anchors": anchors(os.path.join(out, f"{name}.png"))}
    print("sprite:", STYLE, SHOT, name)
with open(os.path.join(out, "manifest.json"), "w") as f:
    json.dump(sheet, f, indent=1)
print("portrait: sprites", STYLE, SHOT, len(names), out)
