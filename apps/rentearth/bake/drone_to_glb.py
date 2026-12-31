"""Turn export_drone.py's FBX into the game's .glb: Blender, run headless by
export_drone.sh.

    blender -b -P drone_to_glb.py -- <export folder> out.glb

The drone's armature and one LOD of its mesh come from drone.fbx; each
sequence under clips/ gives only its motion, an action named for it on an NLA
track, so one .glb carries them all. The skill gun is fixed to the arm's last
joint where Unreal attaches it, from that joint's reference pose in rig.json,
as a child of the joint so it follows the arm. The laser's origin and the
gun's muzzle become empty nodes `laser` and `muzzle`, each looking down its
-Z in the game (the way the beam leaves), the muzzle a child of the arm joint.

Materials are plain ones named for what they are, as the game addresses them:
`drone` and `gun` with colour, normal and the pack's packed map (occlusion,
roughness, metal in red, green, blue, as glTF's are, so roughness and metal
are read from it directly); `led`, the lights Unreal's companion drives at
runtime, left dark for the game to light; `glass`, see-through. Unreal's
normal maps are DirectX-handed; their green is flipped for glTF.

The whole model is turned nose to -Z, as the fighter is, in metres.

RENTEARTH_DRONE_LOD     which LOD is kept (default 0; 12k vertices on Aeris)
RENTEARTH_TEXTURE_MAX   largest side of a texture (default 2048)
"""
import json
import math
import os
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

src, out = sys.argv[sys.argv.index("--") + 1 :]
keep = int(os.environ.get("RENTEARTH_DRONE_LOD", "0"))
MAX_TEXTURE = int(os.environ.get("RENTEARTH_TEXTURE_MAX", "2048"))
rig = json.load(open(os.path.join(src, "rig.json")))
slots = json.load(open(os.path.join(src, "textures", "slots.json")))
fbx = dict(use_anim=True, automatic_bone_orientation=False, ignore_leaf_bones=False)


def log(*parts):
    print("drone_to_glb:", *parts)


def imported(path, **extra):
    before = set(bpy.context.scene.objects)
    bpy.ops.import_scene.fbx(filepath=path, **dict(fbx, **extra))
    return [o for o in bpy.context.scene.objects if o not in before]


def detach(o):
    world = o.matrix_world.copy()
    o.parent = None
    o.matrix_world = world


# Unreal is left-handed in centimetres; Blender's FBX import puts Unreal's
# (x, y, z) at (x, -y, z) in metres. MIRROR is that, without the scale.
MIRROR = Matrix.Diagonal((1.0, -1.0, 1.0, 1.0))
UNITS = 0.01


def place(loc):
    return Vector((loc[0], -loc[1], loc[2])) * UNITS


def turn(quat):
    """An Unreal rotation as the same rotation in Blender's hand."""
    x, y, z, w = quat
    return (MIRROR @ Quaternion((w, x, y, z)).to_matrix().to_4x4() @ MIRROR).to_3x3()


bpy.ops.wm.read_factory_settings(use_empty=True)

# ── the drone ──────────────────────────────────────────────────────────────
objects = imported(os.path.join(src, "drone.fbx"))
armature = next(o for o in objects if o.type == "ARMATURE")
meshes = [o for o in objects if o.type == "MESH"]
body = next((o for o in meshes if o.name.upper().endswith(f"_LOD{keep}")), None) or meshes[0]
detach(armature)
detach(body)
for o in objects:
    if o not in (armature, body):
        bpy.data.objects.remove(o, do_unlink=True)
body.parent = armature
body.matrix_parent_inverse = armature.matrix_world.inverted()
if armature.animation_data:
    armature.animation_data.action = None
for action in list(bpy.data.actions):
    bpy.data.actions.remove(action)

# The import has to have put Unreal's space where place() says, or the gun
# and sockets below land somewhere else: check it on the joint the gun rides.
joint = rig["skill_joint"]
pose = rig["skill_joint_pose"]
found = armature.matrix_world @ armature.data.bones[joint].head_local
expected = place(pose["loc"])
log("joint", joint, "at", tuple(round(v, 4) for v in found), "expected", tuple(round(v, 4) for v in expected))
if (found - expected).length > 0.002:
    raise SystemExit(f"drone_to_glb: {joint} imported at {found}, rig.json puts it at {expected}")

joint_world = Matrix.Translation(expected) @ turn(pose["quat"]).to_4x4()
# The exporter takes Blender's +Y to glTF's -Z. A socket looks down Unreal's
# +X; turning the empty -90 degrees about Z puts its +Y there.
LOOK = Matrix.Rotation(math.radians(-90.0), 4, "Z")


def attach(o, world, bone=None):
    o.parent = armature
    if bone:
        o.parent_type = "BONE"
        o.parent_bone = bone
    o.matrix_world = world


# ── the gun ────────────────────────────────────────────────────────────────
gun_objects = imported(os.path.join(src, "gun.fbx"), use_anim=False)
gun = next(o for o in gun_objects if o.type == "MESH")
detach(gun)
for o in gun_objects:
    if o is not gun:
        bpy.data.objects.remove(o, do_unlink=True)
# Its vertices back to Unreal's gun space, through the joint's pose, and into
# Blender's again: the gun as Unreal draws it on the drone at rest.
unreal_space = Matrix.Diagonal((1.0 / UNITS, -1.0 / UNITS, 1.0 / UNITS, 1.0))
x, y, z, w = pose["quat"]
joint_unreal = Matrix.Translation(Vector(pose["loc"])) @ Quaternion((w, x, y, z)).to_matrix().to_4x4()
blender_space = Matrix.Diagonal((UNITS, -UNITS, UNITS, 1.0))
gun.data.transform(blender_space @ joint_unreal @ unreal_space @ gun.matrix_world)
gun.matrix_world = Matrix.Identity(4)
gun.data.update()
gun.name = "gun"
attach(gun, Matrix.Identity(4), joint)

# ── sockets ────────────────────────────────────────────────────────────────
for name, socket in rig["sockets"].items():
    if name.lower() != "laser":
        continue
    laser = bpy.data.objects.new("laser", None)
    bpy.context.scene.collection.objects.link(laser)
    attach(laser, Matrix.Translation(place(socket["loc"])) @ LOOK)
    log("laser at", tuple(round(v, 4) for v in laser.matrix_world.translation))
if rig.get("muzzle"):
    muzzle = bpy.data.objects.new("muzzle", None)
    bpy.context.scene.collection.objects.link(muzzle)
    at = joint_world @ place(rig["muzzle"]["loc"])
    attach(muzzle, Matrix.Translation(at) @ joint_world.to_3x3().to_4x4() @ LOOK, joint)
    log("muzzle at", tuple(round(v, 4) for v in at))

# ── materials ──────────────────────────────────────────────────────────────
images = {}


def image(name, normal):
    """A map at most MAX_TEXTURE on a side, as 8-bit. A normal map's green is
    flipped from Unreal's DirectX hand to glTF's."""
    if name not in images:
        import numpy

        img_src = bpy.data.images.load(os.path.join(src, "textures", name))
        w, h = img_src.size
        if max(w, h) > MAX_TEXTURE:
            s = MAX_TEXTURE / max(w, h)
            w, h = max(1, int(w * s)), max(1, int(h * s))
            img_src.scale(w, h)
        pixels = numpy.empty(w * h * 4, dtype=numpy.float32)
        img_src.pixels.foreach_get(pixels)
        if normal:
            pixels[1::4] = 1.0 - pixels[1::4]
        pixels[3::4] = 1.0
        img = bpy.data.images.new(os.path.splitext(name)[0], w, h, alpha=False, float_buffer=False)
        img.colorspace_settings.name = "sRGB" if not normal and not name.startswith("T_AO") else "Non-Color"
        img.pixels.foreach_set(pixels)
        img.file_format = "PNG"
        img.pack()
        bpy.data.images.remove(img_src)
        images[name] = img
    return images[name]


def textured(name, maps):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    shader = nodes["Principled BSDF"]
    if "color" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(maps["color"], False)
        links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    if "orm" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(maps["orm"], False)
        tex.image.colorspace_settings.name = "Non-Color"
        split = nodes.new("ShaderNodeSeparateColor")
        links.new(tex.outputs["Color"], split.inputs["Color"])
        links.new(split.outputs["Green"], shader.inputs["Roughness"])
        links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    if "normal" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(maps["normal"], True)
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(tex.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    return m


def plain(name, color, roughness, alpha=1.0):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    shader = m.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1.0)
    shader.inputs["Roughness"].default_value = roughness
    shader.inputs["Alpha"].default_value = alpha
    if alpha < 1.0:
        if hasattr(m, "surface_render_method"):
            m.surface_render_method = "BLENDED"
        if hasattr(m, "blend_method"):
            m.blend_method = "BLEND"
    return m


made = {}


def material_for(entry, fallback):
    material = entry.get("material") or ""
    if entry["maps"]:
        key = fallback
        make = lambda: textured(key, entry["maps"])  # noqa: E731
    elif "Light" in material:
        key = "led"
        make = lambda: plain("led", (0.104, 0.104, 0.104), 0.65)  # noqa: E731
    elif "Glass" in material or "Opacity" in material:
        key = "glass"
        make = lambda: plain("glass", (0.02, 0.03, 0.04), 0.05, alpha=0.35)  # noqa: E731
    else:
        key = fallback
        make = lambda: plain(fallback, (0.5, 0.5, 0.5), 0.6)  # noqa: E731
    if key not in made:
        made[key] = make()
    return made[key]


for mesh, entries, fallback in ((body, slots["drone"], "drone"), (gun, slots["gun"], "gun")):
    if len(mesh.material_slots) != len(entries):
        raise SystemExit(f"drone_to_glb: {mesh.name} has {len(mesh.material_slots)} slots, Unreal listed {len(entries)}")
    for slot, entry in zip(mesh.material_slots, entries):
        slot.material = material_for(entry, fallback)
        log("slot", mesh.name, entry["slot"], entry.get("material"), "->", slot.material.name)

# ── clips ──────────────────────────────────────────────────────────────────
RENAME = {
    "fl": "forward_left", "fr": "forward_right", "bl": "backward_left", "br": "backward_right",
    "fw": "forward", "b": "backward", "l": "left", "r": "right",
    "fwl": "forward_left", "fwr": "forward_right", "deployarm": "deploy_arm",
    "yawl": "yaw_left", "yawr": "yaw_right", "startnotarm": "start_unarmed", "sk_droneoff": "off",
}


def clip_name(asset):
    n = asset.lower()
    for prefix in ("as_aeris_", "as_drone"):
        if n.startswith(prefix):
            n = n[len(prefix):]
    return RENAME.get(n, n)


armature.animation_data_create()
for asset in rig["clips"]:
    clip_objects = imported(os.path.join(src, "clips", asset + ".fbx"))
    source = next(o for o in clip_objects if o.type == "ARMATURE")
    action = source.animation_data.action
    action.name = clip_name(asset)
    action.use_fake_user = True
    for o in clip_objects:
        bpy.data.objects.remove(o, do_unlink=True)
for action in bpy.data.actions:
    if action.use_fake_user:
        track = armature.animation_data.nla_tracks.new()
        track.name = action.name
        track.strips.new(action.name, int(action.frame_range[0]), action)
armature.animation_data.action = None
log("clips", sorted(a.name for a in bpy.data.actions))

# ── nose to -Z ─────────────────────────────────────────────────────────────
# Unreal's +X is the nose and lands on Blender's +X; glTF's -Z is Blender's
# +Y, so the drone turns +90 degrees about Z under a root named for it.
top = bpy.data.objects.new(os.path.splitext(os.path.basename(out))[0], None)
bpy.context.scene.collection.objects.link(top)
armature.parent = top
top.matrix_world = Matrix.Rotation(math.radians(90.0), 4, "Z")
bpy.context.view_layer.update()

for o in list(bpy.context.scene.objects):
    if o not in (top, armature, body, gun) and o.name not in ("laser", "muzzle"):
        bpy.data.objects.remove(o, do_unlink=True)

bpy.ops.export_scene.gltf(
    filepath=out,
    export_format="GLB",
    export_animations=True,
    export_animation_mode="NLA_TRACKS",
    export_skins=True,
    export_all_influences=False,
    export_morph=False,
    export_yup=True,
    export_image_format="AUTO",
)
dims = [round(v, 3) for v in body.dimensions]
log("wrote", out, os.path.getsize(out), "bytes; body", len(body.data.vertices), "verts,", dims, "m; gun", len(gun.data.vertices), "verts")
