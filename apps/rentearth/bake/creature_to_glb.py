"""Turn a creature sold as FBX (a Fab pack for Unity or Unreal: one mesh file,
a file per sequence, PBR maps) into the game's: one .glb with every sequence
by name, its meshes joined by material at three levels of detail, and its
maps as glTF reads them, for each of its skins.

    blender -b -P creature_to_glb.py -- <source dir> <out dir>

<source dir> is the store's copy of the pack (`bake/unitypackage.py` takes
one out of a .unitypackage) with a `creature.json` saying what is where:

    {"mesh": "Mesh/x.fbx", "animations": "Animations", "clip": "@(.+)\\.fbx",
     "names": {"Idle1": "idle", ...}, "skins": {"1": {"Body": {...maps}}}}

Writes `<out dir>/creature.glb`, `<out dir>/creature.json` (each
sequence's speed, start and length, and the skins), and each skin's maps
as PNG under `<out dir>/skin<n>/`; the .glb carries the first skin's.

- A sequence's file carries its animator's rig controls besides the
  skeleton; only the armature's own action is kept. Its root bone's travel
  over the clip is its speed, and is taken out: the game moves the creature.
- Unity's MetalGloss map is metal in red and smoothness in alpha; glTF's
  metallic-roughness map is roughness in green and metal in blue, and its
  occlusion is red: the occlusion map and the MetalGloss one are packed into
  one, as glTF reads it.
- Meshes sharing a material are joined (sixteen draws a creature were
  sixteen draws a creature), and each joined mesh written at its whole
  (`.lod0`), a third (`.lod1`) and a tenth (`.lod2`): the game draws one by
  distance, as it does gear.

RENTEARTH_CREATURE_KEEP   share of triangles at the finest level (default 0.5)
RENTEARTH_CREATURE_MAP    longest side of a map (default 2048)
"""
import json
import os
import re
import sys

import bpy
import numpy

source, out = sys.argv[sys.argv.index("--") + 1 :]
spec = json.load(open(os.path.join(source, "creature.json")))
KEEP = float(os.environ.get("RENTEARTH_CREATURE_KEEP", "0.5"))
COARSER = [1.0 / 3.0, 0.3]
MAP = int(os.environ.get("RENTEARTH_CREATURE_MAP", "2048"))
os.makedirs(out, exist_ok=True)

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene


def imported(path, anim):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.fbx(filepath=path, use_anim=anim, automatic_bone_orientation=False, ignore_leaf_bones=False)
    return [o for o in bpy.data.objects if o not in before]


def curves(action):
    """An action's curves, through Blender 5's layered actions or the older flat list."""
    if hasattr(action, "fcurves"):
        return list(action.fcurves)
    found = []
    for layer in action.layers:
        for strip in layer.strips:
            for bag in strip.channelbags:
                found.extend(bag.fcurves)
    return found


# The creature: its armature and meshes, at rest.
objects = imported(os.path.join(source, spec["mesh"]), anim=False)
armature = next(o for o in objects if o.type == "ARMATURE")
meshes = [o for o in objects if o.type == "MESH"]
ROOT = spec.get("root", "root")

def resting(rig, bone):
    """A bone's rest, from its parent's."""
    b = rig.data.bones[bone]
    return b.parent.matrix_local.inverted() @ b.matrix_local if b.parent else b.matrix_local


def transferred(source_rig, target_rig, name):
    """A sequence moved from the rig it came on to the creature's, frame by
    frame and bone by bone: each bone given the same place in its parent as
    it has there. A sequence's file need not stand its skeleton at rest as
    the mesh's does (this pack's do not: a hoof half a metre off), and an
    action is kept as each bone's change from its own rest, so put on the
    creature as it is the clip bent it out of shape. FBX holds each bone's
    place in its parent outright, which is what is matched here."""
    source = source_rig.animation_data.action
    start, end = (int(round(v)) for v in source.frame_range)
    action = bpy.data.actions.new(name)
    action.use_fake_user = True
    target_rig.animation_data.action = action
    bones = [b.name for b in target_rig.pose.bones if b.name in source_rig.pose.bones]
    rest = {b: (resting(source_rig, b), resting(target_rig, b).inverted()) for b in bones}
    for pose_bone in target_rig.pose.bones:
        pose_bone.rotation_mode = "QUATERNION"
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        for bone in bones:
            theirs, ours = rest[bone]
            pose_bone = target_rig.pose.bones[bone]
            pose_bone.matrix_basis = ours @ theirs @ source_rig.pose.bones[bone].matrix_basis
            pose_bone.keyframe_insert("location", frame=frame, group=bone)
            pose_bone.keyframe_insert("rotation_quaternion", frame=frame, group=bone)
            pose_bone.keyframe_insert("scale", frame=frame, group=bone)
    return action


# Each sequence moved onto the creature's own armature.
fps = scene.render.fps / scene.render.fps_base
pattern = re.compile(spec.get("clip", r"@(.+)\.fbx$"), re.IGNORECASE)
names = spec.get("names", {})
sequences = {}
armature.animation_data_create()
folder = os.path.join(source, spec["animations"])
for file in sorted(os.listdir(folder)):
    match = pattern.search(file)
    if not match:
        continue
    stem = match.group(1)
    name = names.get(stem, re.sub(r"(?<!^)(?=[A-Z])", "_", stem).lower())
    loaded = imported(os.path.join(folder, file), anim=True)
    rig = next((o for o in loaded if o.type == "ARMATURE" and o.animation_data and o.animation_data.action), None)
    if rig is None:
        print("creature_to_glb: no armature action in", file)
    else:
        action = transferred(rig, armature, name)
        start, end = (int(round(v)) for v in action.frame_range)
        # The root's travel over the clip, in the creature's world, is its
        # speed; its keys are then held where it stands.
        bone = armature.pose.bones.get(ROOT)
        travelled = 0.0
        if bone is not None:
            scene.frame_set(start)
            first = (armature.matrix_world @ bone.matrix).translation.copy()
            scene.frame_set(end)
            last = (armature.matrix_world @ bone.matrix).translation.copy()
            travelled = ((last.x - first.x) ** 2 + (last.y - first.y) ** 2) ** 0.5
            # The ground plane is the armature's own XY (Unity's FBX stands
            # it up a quarter turn): only those two of the root's keys go;
            # a jump's rise is the creature's and stays.
            for curve in curves(action):
                if curve.data_path == f'pose.bones["{ROOT}"].location' and curve.array_index != 1:
                    rest = curve.keyframe_points[0].co[1] if len(curve.keyframe_points) else 0.0
                    for key in curve.keyframe_points:
                        key.co[1] = key.handle_left[1] = key.handle_right[1] = rest
                    curve.update()
        length = (end - start) / fps
        speed = travelled / length if length else 0.0
        # Walked in place, the pace is the feet's: a foot on the ground slides
        # back under the body as fast as the body goes over it. Each foot's
        # speed along the way the creature faces, on the frames it is down
        # (within a few centimetres of its lowest), is the pace.
        feet = [armature.pose.bones.get(f) for f in spec.get("feet", ["ball_l", "ball_r"])]
        if speed <= 0.2 and all(feet) and any(name.startswith(g) for g in spec.get("gaits", ["walk", "run"])):
            facing = spec.get("facing", [0.0, -1.0, 0.0])
            paces = []
            for foot in feet:
                track = []
                for frame in range(start, end + 1):
                    scene.frame_set(frame)
                    at = armature.matrix_world @ foot.head
                    track.append((at.x * facing[0] + at.y * facing[1] + at.z * facing[2], at.z))
                # Its longest stretch on the ground: how far it slid over how
                # long, the slow frames of setting down and lifting off and all.
                low = min(z for _, z in track)
                down, best = [], []
                for along, z in track + [(0.0, low + 1.0)]:
                    if z < low + 0.04:
                        down.append(along)
                    else:
                        best = max(best, down, key=len)
                        down = []
                if len(best) > 2:
                    paces.append((max(best) - min(best)) * fps / (len(best) - 1))
            if paces:
                speed = sum(paces) / len(paces)
        sequences[name] = {
            "speed": round(speed if speed > 0.2 else 0.0, 3),
            "start": round(start / fps, 4),
            "length": round(length, 4),
        }
        print("creature_to_glb:", name, sequences[name])
    for o in loaded:
        bpy.data.objects.remove(o, do_unlink=True)

# Every other action the files brought (their rigs' controls) goes.
for action in list(bpy.data.actions):
    if action.name not in sequences:
        bpy.data.actions.remove(action)
armature.animation_data.action = None
for name, action in bpy.data.actions.items():
    track = armature.animation_data.nla_tracks.new()
    track.name = name
    track.strips.new(name, int(action.frame_range[0]), action)


# Maps, as glTF reads them, for each skin.
def load(path):
    image = bpy.data.images.load(os.path.join(source, path))
    w, h = image.size
    if max(w, h) > MAP:
        k = MAP / max(w, h)
        image.scale(max(1, int(w * k)), max(1, int(h * k)))
    w, h = image.size
    pixels = numpy.empty(w * h * 4, dtype=numpy.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(h, w, 4), (w, h)


def write(pixels, size, path, data):
    """A map saved: colour as JPEG, data (normals, packed ORM) as PNG, which
    JPEG's blocks would bend."""
    w, h = size
    image = bpy.data.images.new(os.path.basename(path), w, h, alpha=not path.endswith(".jpg"), float_buffer=False)
    image.colorspace_settings.name = "Non-Color" if data else "sRGB"
    image.pixels.foreach_set(pixels.ravel())
    image.filepath_raw = path
    image.file_format = "JPEG" if path.endswith(".jpg") else "PNG"
    if path.endswith(".jpg"):
        scene.render.image_settings.quality = 90
    image.save()
    return image


EXT = {"base": "jpg", "emissive": "jpg", "normal": "png", "orm": "png"}


skins = {}
for skin, materials in spec["skins"].items():
    folder = os.path.join(out, f"skin{skin}")
    os.makedirs(folder, exist_ok=True)
    made = {}
    for material, maps in materials.items():
        made[material] = {}
        if maps.get("base"):
            pixels, size = load(maps["base"])
            made[material]["base"] = write(pixels, size, os.path.join(folder, f"{material}_base.jpg"), False)
        if maps.get("normal"):
            pixels, size = load(maps["normal"])
            made[material]["normal"] = write(pixels, size, os.path.join(folder, f"{material}_normal.png"), True)
        if maps.get("emissive"):
            pixels, size = load(maps["emissive"])
            made[material]["emissive"] = write(pixels, size, os.path.join(folder, f"{material}_emissive.jpg"), False)
        if maps.get("metal_gloss") or maps.get("ao"):
            metal, size = load(maps["metal_gloss"]) if maps.get("metal_gloss") else (None, None)
            ao, ao_size = load(maps["ao"]) if maps.get("ao") else (None, None)
            size = size or ao_size
            if ao is not None and ao.shape[:2] != (size[1], size[0]):
                ao = None
            packed = numpy.ones((size[1], size[0], 4), dtype=numpy.float32)
            packed[..., 0] = ao[..., 0] if ao is not None else 1.0
            if metal is not None:
                packed[..., 1] = 1.0 - metal[..., 3]
                packed[..., 2] = metal[..., 0]
            made[material]["orm"] = write(packed, size, os.path.join(folder, f"{material}_orm.png"), True)
        print("creature_to_glb: skin", skin, material, sorted(made[material]))
    skins[skin] = {m: {k: f"skin{skin}/{m}_{k}.{EXT[k]}" for k in v} for m, v in made.items()}


def material(name, maps, plain):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    shader = nodes["Principled BSDF"]
    if "base" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = maps["base"]
        links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    if "normal" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = maps["normal"]
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(tex.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    if "orm" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = maps["orm"]
        split = nodes.new("ShaderNodeSeparateColor")
        links.new(tex.outputs["Color"], split.inputs["Color"])
        links.new(split.outputs["Green"], shader.inputs["Roughness"])
        links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    if "emissive" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = maps["emissive"]
        links.new(tex.outputs["Color"], shader.inputs["Emission Color"])
        shader.inputs["Emission Strength"].default_value = 1.0
    if plain:
        # A material the pack carries no maps for (its glass): plain values.
        shader.inputs["Base Color"].default_value = plain.get("colour", [0.05, 0.08, 0.1, 1.0])
        shader.inputs["Roughness"].default_value = plain.get("roughness", 0.1)
        shader.inputs["Metallic"].default_value = plain.get("metallic", 0.0)
        if "emission" in plain:
            shader.inputs["Emission Color"].default_value = plain["emission"]
            shader.inputs["Emission Strength"].default_value = 1.0
    return m


# The first skin's maps go in the .glb: the material each mesh's slot names.
first_skin = next(iter(spec["skins"]))
made_by = {}
for skin, materials in spec["skins"].items():
    if skin != first_skin:
        continue
    for name in materials:
        made_by[name] = {
            kind: bpy.data.images.load(os.path.join(out, f"skin{skin}/{name}_{kind}.{EXT[kind]}"))
            for kind in EXT
            if os.path.isfile(os.path.join(out, f"skin{skin}/{name}_{kind}.{EXT[kind]}"))
        }
        for kind, image in made_by[name].items():
            if kind in ("normal", "orm"):
                image.colorspace_settings.name = "Non-Color"
plain = spec.get("plain", {})


def which(slot_name):
    """The spec's material a slot is, by the longest name it starts with or contains."""
    known = list(spec["skins"][first_skin]) + list(plain)
    hits = [m for m in known if m.lower() in slot_name.lower()]
    return max(hits, key=len) if hits else None


by_material = {}
for mesh in meshes:
    key = which(mesh.material_slots[0].material.name) if mesh.material_slots and mesh.material_slots[0].material else "other"
    by_material.setdefault(key or "other", []).append(mesh)
made_materials = {key: material(f"creature_{key}", made_by.get(key, {}), plain.get(key)) for key in by_material}

joined = []
for key, parts in by_material.items():
    bpy.ops.object.select_all(action="DESELECT")
    for part in parts:
        part.select_set(True)
        while part.data.color_attributes:
            part.data.color_attributes.remove(part.data.color_attributes[0])
    bpy.context.view_layer.objects.active = parts[0]
    if len(parts) > 1:
        bpy.ops.object.join()
    whole = bpy.context.view_layer.objects.active
    whole.data.materials.clear()
    whole.data.materials.append(made_materials[key])
    whole.name = whole.data.name = key
    joined.append(whole)


def thinned(mesh, ratio, name):
    copy = mesh.copy()
    copy.data = mesh.data.copy()
    bpy.context.scene.collection.objects.link(copy)
    if ratio < 0.999:
        thin = copy.modifiers.new("thin", "DECIMATE")
        thin.ratio = ratio
        # The armature's modifier must come after: the thinning is of the
        # mesh at rest.
        bpy.context.view_layer.objects.active = copy
        bpy.ops.object.modifier_move_to_index(modifier="thin", index=0)
        bpy.ops.object.modifier_apply(modifier="thin")
    copy.name = copy.data.name = name
    return copy


levels = []
for whole in joined:
    ratio = KEEP
    for level, step in enumerate([1.0] + COARSER):
        ratio *= step
        levels.append(thinned(whole, ratio, f"{whole.name}.lod{level}"))
    bpy.data.objects.remove(whole, do_unlink=True)
for o in list(bpy.data.objects):
    if o.type == "EMPTY" and o.parent is None and not o.children:
        bpy.data.objects.remove(o, do_unlink=True)

# ---- vertex animation textures -------------------------------------------
# For a crowd: each level of detail named in the spec's "vat" has its posed
# vertices sampled through the sequences it names, so the game can draw a
# crowd of them with no skeleton, every one in one instanced draw, its shader
# reading where each vertex is at its sequence's moment.
#
# Each vertex of the level's meshes is given a second UV set, its place in
# the textures (column, row of its block): glTF splits vertices along seams
# and its index would not survive, but a UV is carried to every copy. A
# frame is a block of rows, `rows` of `width` texels, one a vertex; every
# frame of every sequence follows the last. Positions and normals are the
# creature's own space as glTF has it (y up), metres from its feet: positions
# RGBA half floats, normals RGBA signed bytes, one file each.
#
# Every sequence is sampled unless the spec lists some; "loops" names those
# that go round and "rates" the ones sampled at their own frames a second (a
# slow idle needs fewer: the shader blends between frames).
VAT = spec.get("vat")
# The longest side a texture may have on every GPU the game runs on.
SIDE = 8192
written_vat = {}
if VAT:
    deps = bpy.context.evaluated_depsgraph_get
    armature.animation_data.use_nla = False
    for level in VAT.get("lods", [1]):
        parts = sorted((o for o in levels if o.name.endswith(f".lod{level}")), key=lambda o: o.name)
        count = sum(len(part.data.vertices) for part in parts)
        # As few rows a frame as fit across, and no wider than they need.
        rows = -(-count // SIDE)
        WIDTH = -(-count // rows)
        count = 0
        for part in parts:
            layer = part.data.uv_layers.new(name="vat")
            n = len(part.data.vertices)
            index = numpy.empty(len(part.data.loops), dtype=numpy.int64)
            part.data.loops.foreach_get("vertex_index", index)
            index += count
            uv = numpy.stack([index % WIDTH, index // WIDTH], axis=1).astype(numpy.float32) + 0.5
            layer.data.foreach_set("uv", uv.ravel())
            count += n
        clips, frames_pos, frames_nrm, first = {}, [], [], 0
        for name in VAT.get("clips") or sorted(sequences):
            loops = name in VAT.get("loops", [])
            rate = VAT.get("rates", {}).get(name, VAT.get("fps", 20))
            action = bpy.data.actions.get(name)
            if action is None:
                print("creature_to_glb: vat has no", name)
                continue
            armature.animation_data.action = action
            if getattr(action, "slots", None):
                armature.animation_data.action_slot = action.slots[0]
            start, end = action.frame_range
            seconds = (end - start) / fps
            # A whole number of steps, so a loop's last meets its first; one
            # that does not loop has its last pose too.
            steps = max(1, int(round(seconds * rate)))
            rate = steps / seconds
            samples = steps + (0 if loops else 1)
            for k in range(samples):
                at = start + min(k / rate, seconds) * fps
                scene.frame_set(int(at), subframe=at - int(at))
                graph = deps()
                pos = numpy.zeros((rows * WIDTH, 4), dtype=numpy.float32)
                nrm = numpy.zeros((rows * WIDTH, 4), dtype=numpy.float32)
                offset = 0
                for part in parts:
                    evaluated = part.evaluated_get(graph)
                    mesh = evaluated.to_mesh()
                    n = len(mesh.vertices)
                    co = numpy.empty(n * 3, dtype=numpy.float32)
                    no = numpy.empty(n * 3, dtype=numpy.float32)
                    mesh.vertices.foreach_get("co", co)
                    mesh.vertices.foreach_get("normal", no)
                    world = numpy.array(evaluated.matrix_world, dtype=numpy.float32)
                    co = co.reshape(n, 3) @ world[:3, :3].T + world[:3, 3]
                    no = no.reshape(n, 3) @ world[:3, :3].T
                    no /= numpy.maximum(numpy.linalg.norm(no, axis=1, keepdims=True), 1e-8)
                    # Blender's z up to glTF's y up: (x, z, -y).
                    pos[offset : offset + n, :3] = numpy.stack([co[:, 0], co[:, 2], -co[:, 1]], axis=1)
                    nrm[offset : offset + n, :3] = numpy.stack([no[:, 0], no[:, 2], -no[:, 1]], axis=1)
                    pos[offset : offset + n, 3] = 1.0
                    offset += n
                    evaluated.to_mesh_clear()
                frames_pos.append(pos)
                frames_nrm.append(nrm)
            clips[name] = {"first": first, "frames": samples, "fps": round(rate, 5), "loop": loops}
            first += samples
        if first * rows > SIDE:
            sys.exit(f"creature_to_glb: vat {level} is {first * rows} rows, over {SIDE}")
        numpy.concatenate(frames_pos).astype(numpy.float16).tofile(os.path.join(out, f"vat{level}_pos.bin"))
        numpy.rint(numpy.concatenate(frames_nrm) * 127.0).astype(numpy.int8).tofile(
            os.path.join(out, f"vat{level}_nrm.bin"))
        layout = {"width": WIDTH, "rows": rows, "vertices": count, "frames": first, "clips": clips,
                  "meshes": [o.name for o in parts]}
        with open(os.path.join(out, f"vat{level}.json"), "w") as f:
            json.dump(layout, f, indent=1)
        written_vat[level] = layout
        print("creature_to_glb: vat", level, count, "vertices,", first, "frames,",
              round(first * rows * WIDTH * 12 / 1e6, 1), "MB")
    armature.animation_data.action = None
    armature.animation_data.use_nla = True

triangles = {o.name: sum(len(p.vertices) - 2 for p in o.data.polygons) for o in levels}
print("creature_to_glb: triangles", triangles)
bpy.ops.object.select_all(action="DESELECT")
for o in levels + [armature]:
    o.select_set(True)
path = os.path.join(out, "creature.glb")
bpy.ops.export_scene.gltf(
    filepath=path,
    export_format="GLB",
    use_selection=True,
    export_animations=True,
    export_animation_mode="NLA_TRACKS",
    export_skins=True,
    export_all_influences=False,
    export_morph=False,
    export_yup=True,
    export_tangents=True,
    export_image_format="JPEG",
    export_jpeg_quality=88,
    export_force_sampling=True,
)
with open(os.path.join(out, "creature.json"), "w") as f:
    json.dump({"sequences": sequences, "skins": skins, "triangles": triangles}, f, indent=1)
print("creature_to_glb: wrote", path, os.path.getsize(path))
