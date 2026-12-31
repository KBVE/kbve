"""Put a CMU motion-capture trial (the 2010 MotionBuilder-friendly BVH) onto
the UEFN mannequin's skeleton as an FBX the anim packs borrow from: Blender,
run headless by cmu.sh.

    blender -b -P cmu_to_mannequin.py -- mannequin.fbx trial.bvh out.fbx

Each mapped bone takes the turn its CMU bone made from the trial's first
frame, a T-pose: a limb's onto the mannequin's swung from its A-pose onto
that T-pose's direction, the trunk's onto it as it stands, since CMU's
clavicles start low at the neck and aligned to them the shoulders shrugged.
Bones between mapped ones (spine_02, spine_04) stay at rest. The pelvis is set where the hips are with the CMU figure sized to
the mannequin's legs; the start-to-end travel goes on the root, which the
pack bake takes out and reports as speed. Fingers hold the template's first
frame, as CMU has none. Sampled at 30 Hz from the trial's 120.
"""
import math
import sys

import bpy
from mathutils import Matrix, Quaternion, Vector

template, bvh, out = sys.argv[sys.argv.index("--") + 1 :]
FPS = 30

# mannequin bone: (CMU bone, and for a limb the CMU joint and mannequin bone it points at)
MAP = {
    "pelvis": ("Hips", None, None),
    "spine_01": ("LowerBack", None, None),
    "spine_03": ("Spine", None, None),
    "spine_05": ("Spine1", None, None),
    "neck_01": ("Neck", None, None),
    "neck_02": ("Neck1", None, None),
    "head": ("Head", None, None),
}
for side, s in (("Left", "l"), ("Right", "r")):
    MAP.update({
        f"clavicle_{s}": (f"{side}Shoulder", None, None),
        f"upperarm_{s}": (f"{side}Arm", f"{side}ForeArm", f"lowerarm_{s}"),
        f"lowerarm_{s}": (f"{side}ForeArm", f"{side}Hand", f"hand_{s}"),
        f"hand_{s}": (f"{side}Hand", f"{side}FingerBase", f"middle_01_{s}"),
        f"thigh_{s}": (f"{side}UpLeg", f"{side}Leg", f"calf_{s}"),
        f"calf_{s}": (f"{side}Leg", f"{side}Foot", f"foot_{s}"),
        f"foot_{s}": (f"{side}Foot", f"{side}ToeBase", f"ball_{s}"),
        f"ball_{s}": (f"{side}ToeBase", None, None),
    })
FINGERS = ("thumb", "index", "middle", "ring", "pinky")


def rotation(m):
    return m.to_3x3().normalized().to_quaternion()


def bvh_frames(path):
    with open(path) as f:
        for line in f:
            if line.startswith("Frames:"):
                frames = int(line.split()[1])
            elif line.startswith("Frame Time:"):
                return frames, float(line.split()[2])
    raise RuntimeError(f"no frame header in {path}")


bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.render.fps, scene.render.fps_base = FPS, 1.0

bpy.ops.import_scene.fbx(filepath=template, use_anim=True, automatic_bone_orientation=False, ignore_leaf_bones=False)
target = next(o for o in scene.objects if o.type == "ARMATURE")
for o in list(scene.objects):
    if o is not target:
        bpy.data.objects.remove(o, do_unlink=True)
held = {}
if target.animation_data and target.animation_data.action:
    scene.frame_set(int(target.animation_data.action.frame_range[0]))
    held = {b.name: b.matrix_basis.copy() for b in target.pose.bones if b.name.startswith(FINGERS)}
    old = target.animation_data.action
    target.animation_data.action = None
    bpy.data.actions.remove(old)
for b in target.pose.bones:
    b.matrix_basis.identity()
bpy.context.view_layer.update()

frames, frame_time = bvh_frames(bvh)
step = max(1, round(1.0 / FPS / frame_time))
bpy.ops.import_anim.bvh(filepath=bvh, axis_forward="-Z", axis_up="Y", rotate_mode="NATIVE", frame_start=1,
                        update_scene_fps=False, update_scene_duration=False, global_scale=1.0)
source = next(o for o in scene.objects if o.type == "ARMATURE" and o is not target)

tw = target.matrix_world
rest = {b.name: b.matrix_local.copy() for b in target.data.bones}
head_t = lambda name: tw @ rest[name].translation


def source_world(name):
    return source.matrix_world @ source.pose.bones[name].matrix


# The trial's first frame is its T-pose. The CMU figure is turned to face as
# the mannequin does (left hip toward +x) and sized by hip height over the ankles.
scene.frame_set(1)
bpy.context.view_layer.update()
s_head = lambda n: source_world(n).translation
hip_line = s_head("LeftUpLeg") - s_head("RightUpLeg")
across = head_t("thigh_l") - head_t("thigh_r")
source.rotation_euler.z += math.atan2(across.y, across.x) - math.atan2(hip_line.y, hip_line.x)
bpy.context.view_layer.update()
s_floor = (s_head("LeftFoot").z + s_head("RightFoot").z) / 2
t_floor = (head_t("foot_l").z + head_t("foot_r").z) / 2
size = (head_t("pelvis").z - t_floor) / (s_head("Hips").z - s_floor)

posed_from = {}
aligned = {}
turns = {}
for name, (cmu, aim, toward) in MAP.items():
    posed_from[name] = rotation(source_world(cmu))
    if aim is None:
        parent = target.data.bones[name].parent
        turns[name] = turns.get(parent.name, Quaternion()) if parent else Quaternion()
    else:
        turns[name] = (head_t(toward) - head_t(name)).rotation_difference(s_head(aim) - s_head(cmu))
    aligned[name] = turns[name] @ rotation(tw @ rest[name])

order = []


def visit(bone):
    order.append(bone)
    for child in bone.children:
        visit(child)


for bone in target.data.bones:
    if bone.parent is None:
        visit(bone)

samples = list(range(1 + step, frames + 1, step))
inv_tw_rot = rotation(tw).inverted()
inv_scale = 1.0 / tw.to_scale().x
hips = []
poses = []
facing = Vector((0.0, 0.0, 0.0))
for frame in samples:
    scene.frame_set(frame)
    poses.append({
        name: rotation(source_world(cmu)) @ posed_from[name].inverted() @ aligned[name]
        for name, (cmu, _, _) in MAP.items()
    })
    p = s_head("Hips")
    hips.append(Vector((p.x * size, p.y * size, (p.z - s_floor) * size + t_floor)))
    facing += (s_head("LeftUpLeg") - s_head("RightUpLeg")).to_2d().normalized().to_3d()

# Faced as the trial faces on the whole, not as it stood for the T-pose: an
# actor who turned to wave waved away from the camera.
turn = Quaternion((0.0, 0.0, 1.0), math.atan2(across.y, across.x) - math.atan2(facing.y, facing.x))
poses = [{name: inv_tw_rot @ turn @ world for name, world in want.items()} for want in poses]
hips = [turn @ p for p in hips]

first = hips[0].copy()
last = hips[-1].copy()
action = bpy.data.actions.new("cmu")
target.animation_data_create()
target.animation_data.action = action
for b in target.pose.bones:
    b.rotation_mode = "QUATERNION"
base = target.location.copy()
for i, want in enumerate(poses):
    frame = i + 1
    t = i / max(1, len(poses) - 1)
    root = Vector((first.x + (last.x - first.x) * t, first.y + (last.y - first.y) * t, 0.0))
    target.location = (base.x + root.x - first.x, base.y + root.y - first.y, base.z)
    target.keyframe_insert("location", frame=frame)
    pelvis_world = Vector((hips[i].x - root.x, hips[i].y - root.y, hips[i].z))
    pose = {}
    for bone in order:
        name = bone.name
        local_rest = rest[name] if bone.parent is None else rest[bone.parent.name].inverted() @ rest[name]
        parent = Matrix.Identity(4) if bone.parent is None else pose[bone.parent.name]
        placed = parent @ local_rest
        if name in want:
            head = placed.translation
            if name == "pelvis":
                head = pelvis_world * inv_scale
            pose[name] = Matrix.Translation(head) @ want[name].to_matrix().to_4x4()
            basis = local_rest.inverted() @ parent.inverted() @ pose[name]
        else:
            basis = held.get(name, Matrix.Identity(4))
            pose[name] = placed @ basis
        pb = target.pose.bones[name]
        pb.matrix_basis = basis
        if name in want or name in held:
            pb.keyframe_insert("rotation_quaternion", frame=frame)
            if name == "pelvis":
                pb.keyframe_insert("location", frame=frame)
scene.frame_start, scene.frame_end = 1, len(poses)

bpy.data.objects.remove(source, do_unlink=True)
for o in scene.objects:
    o.select_set(o is target)
bpy.context.view_layer.objects.active = target
bpy.ops.export_scene.fbx(
    filepath=out, use_selection=True, object_types={"ARMATURE"}, add_leaf_bones=False,
    bake_anim=True, bake_anim_use_all_actions=False, bake_anim_use_nla_strips=False,
    bake_anim_simplify_factor=0.0, armature_nodetype="NULL", primary_bone_axis="Y",
    secondary_bone_axis="X", apply_scale_options="FBX_SCALE_NONE",
)
travel = (last - first).to_2d().length
print(f"cmu_to_mannequin: wrote {out} frames {len(poses)} seconds {len(poses) / FPS:.2f} travel {travel:.2f} m size {size:.4f}")
