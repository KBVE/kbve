"""Turn Unreal's exports into the game's .glb: Blender, run headless by
export_fbx.sh.

    blender -b -P fbx_to_glb.py -- face.fbx textures/ hair/ out.glb walk.fbx idle.fbx ...

Each motion FBX holds the body, its armature and one sequence, and moves
cleanly; all were exported from the same body, so their armatures are one
and the same. The first gives the body; the rest give only their motion,
each action named for its file, so one .glb carries every sequence and every
texture once. The face FBX is the face mesh on its own facial skeleton; its
weights on bones the body shares (neck, head) are kept and its facial rig's
are folded into the head: no expression, a neck that bends with the body's. Neither carries textures:
each slot gets a plain material from the colour and normal maps Unreal's
built material instances use, as `textures/slots.json` lists them, and a
slot with none (wet layers over the eye, hidden sections) has its faces
removed. Unreal's normal maps are DirectX-handed; their green is flipped for
glTF.

Hair is the grooms' cards, which are plain geometry where strands are not: each
card mesh rides the head bone, its material the hair's colour with the cards
atlas's coverage (its red) as alpha, named `hair_<groom>` so the game cuts it
out double-sided.

RENTEARTH_FBX_KEEP_LOD (default 1) picks which of each FBX's LODs is kept.
RENTEARTH_ANIM_ONLY=1 writes the skeleton and the sequences alone, an
animation pack the game plays on the character (`bake/anim_pack.sh`); the
first motion still gives the skeleton, and is not itself kept.
RENTEARTH_PACK_PLACED=1 keeps each sequence where its source has it from the
origin, for a pack whose sequences share one (`@placed` in its list).
RENTEARTH_HAIR_COLOR (default a near-black brown) is the hair's linear RGB.
Four bone weights a vertex, as bevy reads.
"""
import json
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import gait

face_fbx, texture_dir, hair_dir, out, *motions = sys.argv[sys.argv.index("--") + 1 :]


def called(entry):
    """A sequence of the character's own as it is given: `name@path` to have
    it by another name than its file's."""
    name, _, path = entry.rpartition("@")
    return (name or os.path.splitext(os.path.basename(path))[0]), path


first, motion = called(motions[0])
keep = int(os.environ.get("RENTEARTH_FBX_KEEP_LOD", "1"))


def imported(do):
    before = set(bpy.context.scene.objects)
    do()
    return [o for o in bpy.context.scene.objects if o not in before]


def one_lod(objects):
    """Of an FBX's LOD meshes, the one asked for; the rest removed."""
    meshes = [o for o in objects if o.type == "MESH"]
    wanted = [o for o in meshes if f"_LOD{keep}" in o.name.upper()] or [o for o in meshes if "_LOD" not in o.name.upper()] or meshes[:1]
    for o in meshes:
        if o not in wanted:
            bpy.data.objects.remove(o, do_unlink=True)
    return wanted


def stem(name):
    """`MI_Body_Baked_Body.001` and `MI_Body` both stem to `mi_body`."""
    name = name.split(".")[0].lower()
    return name.split("_baked")[0]


bpy.ops.wm.read_factory_settings(use_empty=True)
fbx = dict(use_anim=True, automatic_bone_orientation=False, ignore_leaf_bones=False)
body_objects = imported(lambda: bpy.ops.import_scene.fbx(filepath=motion, **fbx))
armature = next(o for o in body_objects if o.type == "ARMATURE")
body = one_lod(body_objects)


def name_action(action, name):
    action.name = name
    action.use_fake_user = True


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


PLACED = os.environ.get("RENTEARTH_PACK_PLACED") == "1"
# Metres from the origin past which a root that never comes nearer is only its source's way of placing it.
OFF_PLACE = 0.25
# Metres further off the origin than it is off its root that a still root may leave the pelvis and be kept.
NEARER = 0.1
JOINTS = ("pelvis", "ball_l", "ball_r", "hand_l", "hand_r")


def unwrapped(rig, action, name):
    """A last frame that leaps back to the first, root and all, taken off: a
    loop's wrap frame written after a sequence that does not loop."""
    scene = bpy.context.scene
    start, end = (int(round(v)) for v in action.frame_range)
    if end - start < 3:
        return
    rig.animation_data.action = action

    def placed(frame):
        scene.frame_set(frame)
        return [(rig.matrix_world @ rig.pose.bones[bone].head).copy() for bone in JOINTS if bone in rig.pose.bones]

    apart = lambda a, b: max((p - q).length for p, q in zip(a, b))
    first, before, nearly, last = placed(start), placed(end - 2), placed(end - 1), placed(end)
    if apart(last, first) < 0.01 and apart(last, nearly) > max(0.05, 4.0 * apart(nearly, before)):
        for curve in curves(action):
            for key in [key for key in curve.keyframe_points if key.co[0] > end - 0.5]:
                curve.keyframe_points.remove(key)
            curve.update()
        print("fbx_to_glb: wrap frame taken off", name, "at", end, "a leap of", round(apart(last, nearly), 3))


def at_rate(action, name):
    """An action's keys moved to the first motion's frame rate, which the
    file is written at: the import sets the scene's rate from each FBX's own."""
    scene = bpy.context.scene
    theirs = scene.render.fps / scene.render.fps_base
    scene.render.fps, scene.render.fps_base = motion_fps
    ours = motion_fps[0] / motion_fps[1]
    if abs(theirs - ours) < 1e-6:
        return
    first = action.frame_range[0]
    for curve in curves(action):
        for key in curve.keyframe_points:
            for point in (key.co, key.handle_left, key.handle_right):
                point[0] = first + (point[0] - first) * ours / theirs
        curve.update()
    print("fbx_to_glb: retimed", name, theirs, "->", ours)


def taken(name, path):
    """An FBX's objects and its armature, its sequence ending where it ends and at the file's rate."""
    objects = imported(lambda: bpy.ops.import_scene.fbx(filepath=path, **fbx))
    rig = next(o for o in objects if o.type == "ARMATURE")
    unwrapped(rig, rig.animation_data.action, name)
    at_rate(rig.animation_data.action, name)
    return objects, rig


def in_place(rig, action, name):
    """Metres a second the sequence carries the body, and its length in
    seconds, then the motion taken out of it. Unreal's FBX carries a walk's
    travel on the root bone, so in the game the model slid forward through
    each loop and snapped back as it began again, on top of being moved; the
    root's travel over the clip is its speed, exactly, and the game alone
    moves the figure. The body's bob is on the pelvis and stays.

    Blender's FBX import makes Unreal's root bone the armature object, so the
    travel is the object's own location keys."""
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    start, end = (int(round(v)) for v in action.frame_range)
    rig.animation_data.action = action
    scene.frame_set(start)
    first = rig.matrix_world.translation.copy()
    scene.frame_set(end)
    last = rig.matrix_world.translation.copy()
    travelled = ((last.x - first.x) ** 2 + (last.y - first.y) ** 2) ** 0.5
    place, roamed = [0.0, 0.0, 0.0], 0.0
    # Where the pelvis is from the root as the sequence begins: off its axis, and over its own height at rest.
    body = (0.0, 0.0, 0.0)
    if "pelvis" in rig.pose.bones:
        scene.frame_set(start)
        span = rig.matrix_world.to_3x3()
        at, rests = span @ rig.pose.bones["pelvis"].head, span @ rig.data.bones["pelvis"].head_local
        body = (at.x, at.y, at.z - rests.z)
    for curve in curves(action):
        if curve.data_path in ("location", 'pose.bones["root"].location') and len(curve.keyframe_points):
            rest = curve.keyframe_points[0].co[1]
            # It is held where the sequence has it standing, the place of
            # its keys nearest the origin, not where it began: a landing
            # begins metres up and nearly two back, still falling, to end
            # at the origin, and held where it began the figure went up that
            # far and back that far each time it came down.
            if curve.data_path == "location":
                keys = [key.co[1] for key in curve.keyframe_points]
                if curve.array_index < 2:
                    roamed = max(roamed, max(keys) - min(keys))
                rest = min(keys, key=abs)
                # A root never near the origin is its source's way of placing
                # it: a fall loop cut from its jump 7.8 m out. So is one that
                # never moves, unless it is what stands the body over the
                # origin, as a gait posed on a slope has it. Only a pair made
                # from one origin means it.
                stood = abs(body[curve.array_index] + rest) < abs(body[curve.array_index]) + NEARER
                still = max(keys) - min(keys) < 0.01 and not stood
                if (still or abs(rest) > OFF_PLACE) and not PLACED:
                    print("fbx_to_glb:", name, "root axis", curve.array_index, "held at the origin, not", round(rest, 3), "m off it")
                    rest = 0.0
                place[curve.array_index] = rest
            for key in curve.keyframe_points:
                key.co[1] = rest
                key.handle_left[1] = rest
                key.handle_right[1] = rest
            curve.update()
    # Unreal's clips end on frames held still: the walk's 46th and 47th are
    # its first again, so looped whole it stopped two frames each time round
    # and seemed to restart before it had finished. The cycle ends where the
    # pose stops changing; the game seeks within that.
    def pose(frame):
        scene.frame_set(frame)
        return [v for name in ("pelvis", "ball_l", "ball_r", "hand_l", "hand_r") if name in rig.pose.bones
                for v in rig.pose.bones[name].head]
    held = end
    while held > start + 1 and max(abs(a - b) for a, b in zip(pose(held), pose(held - 1))) < 1e-3:
        held -= 1
    if held != end:
        travelled *= (held - start) / (end - start)
    length = (held - start) / fps
    speed = travelled / length if length else 0.0
    # A gait made on the spot carries no travel: its speed is what its
    # planted feet cover. Only of a root that never moves, as a pivot's does.
    feet = {"ball_l": [], "ball_r": [], "thigh_l": [], "thigh_r": []}
    if roamed < 0.02 and all(bone in rig.pose.bones for bone in feet) and held - start >= 3:
        for frame in range(start, held + 1):
            scene.frame_set(frame)
            for bone, places in feet.items():
                places.append(tuple(rig.matrix_world @ rig.pose.bones[bone].head))
        hips = [(a[0] - b[0], a[1] - b[1]) for a, b in zip(feet["thigh_l"], feet["thigh_r"])]
        walked = gait.on_the_spot(feet["ball_l"], feet["ball_r"], hips, [frame / fps for frame in range(start, held + 1)])
        if walked is not None:
            print("fbx_to_glb: feet", name, "root", round(speed, 3), "feet", round(walked, 3))
            speed = walked
    # Where the cycle starts in the file: the exporter times a key at frame
    # over fps, and Unreal's clips start at frame 1, not 0.
    measured = {
        "speed": round(speed if speed > 0.2 else 0.0, 3),
        "start": round(start / fps, 4),
        "length": round(length, 4),
    }
    if PLACED:
        measured["placed"] = [round(place[0], 3), round(place[1], 3)]
    return measured


sequences = {}
motion_fps = (bpy.context.scene.render.fps, bpy.context.scene.render.fps_base)
name_action(armature.animation_data.action, first)
sequences[armature.animation_data.action.name] = in_place(armature, armature.animation_data.action, first)
# Where the mannequin's left hand is when it is on its weapon, as the weapon
# sees it, by the set: taken from each set's first sequence borrowed.
on_weapon = {}
WEAPONS = ("rifle", "pistol", "shotgun")


def held(name):
    """The set a sequence that holds a weapon is of, its name as far as the
    weapon's: `lyra_f_pistol` of `lyra_f_pistol_jog_l`. None if it holds none."""
    words = name.split("_")
    return next(("_".join(words[: n + 1]) for n, word in enumerate(words) if word in WEAPONS), None)
# Centimetres off that place within which the hand is on the weapon, and
# past which it has let go.
ON, OFF = 6.0, 15.0
SAMPLES = 16


def supported(rig, start, end, of):
    """How far the left hand is on the weapon through a sequence, nought to
    one at sixteen even steps: a sprint carries a rifle in one hand and a
    vault lets go of it, and a hand the game held to the weapon throughout
    would be dragged after it. The sequences move `weapon_r` with the right
    hand; where the left is from there says whether it is holding on."""
    if "weapon_r" not in rig.pose.bones or "hand_l" not in rig.pose.bones:
        return [1.0] * SAMPLES
    found = []
    for n in range(SAMPLES):
        bpy.context.scene.frame_set(int(round(start + (end - start) * n / (SAMPLES - 1))))
        at = (rig.pose.bones["weapon_r"].matrix.inverted() @ rig.pose.bones["hand_l"].matrix).translation.copy()
        on = on_weapon.setdefault(of, at)
        found.append(round(max(0.0, min(1.0, (OFF - (at - on).length) / (OFF - ON))), 2))
    return found


# The ways of going other than ahead, as a borrowed sequence's name ends.
WAYS = ("fr", "r", "br", "b", "bl", "l", "fl")


def swung(rig, start, end):
    """Degrees a sequence turns the weapon to the left of straight ahead, on
    the whole: stepping aside the set swings the body toward the way gone,
    and standing it holds the weapon across itself, and it looks to an aim
    laid over the sequence to bring the muzzle round. The game turns the
    back by this much the other way. The muzzle is along the weapon bone's
    -X, as the game found it in the hand, and ahead is the way the set's
    sequences of going ahead go, -Y."""
    import math

    if "weapon_r" not in rig.pose.bones:
        return 0.0
    x = y = 0.0
    for n in range(12):
        bpy.context.scene.frame_set(int(round(start + (end - start) * n / 11)))
        muzzle = -(rig.matrix_world @ rig.pose.bones["weapon_r"].matrix).col[0]
        x, y = x + muzzle.x, y + muzzle.y
    return round(math.degrees(math.atan2(x, -y)), 1)


def left_the_ground(rig):
    """Seconds into a rig's sequence that both its feet are first clear of
    where they stood."""
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    start, end = (int(round(v)) for v in rig.animation_data.action.frame_range)
    feet = lambda: min((rig.matrix_world @ rig.pose.bones[b].head).z for b in ("ball_l", "ball_r"))
    scene.frame_set(start)
    stood = feet()
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        if feet() > stood + 0.06:
            return (frame - start) / fps
    return 0.0


MANTLED_FROM = 0.4


def came_down(rig):
    """Seconds into a rig's sequence that it has stopped coming down."""
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    start, end = (int(round(v)) for v in rig.animation_data.action.frame_range)
    heights = []
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        heights.append(rig.matrix_world.translation.z)
    return gait.came_down(heights) / fps


def heading(rig, frame):
    """Degrees counter-clockwise from +X, seen from above, from the pelvis to
    the neck: which way a body lying down lies."""
    import math

    bpy.context.scene.frame_set(frame)
    bones = rig.pose.bones
    way = (rig.matrix_world @ bones["neck_01"].head) - (rig.matrix_world @ bones["pelvis"].head)
    return round(math.degrees(math.atan2(way.y, way.x)), 1)


def faced(rig, frame):
    """How far the chest faces up, one to minus one: on the back or on the
    front. Read off the character's own skeleton once the sequence is put on
    it, where left is left whatever the source called it; the same measure of
    a death's end and a getting up's start says which getting up it lies
    ready for."""
    bpy.context.scene.frame_set(frame)
    m, bones = rig.matrix_world, rig.pose.bones
    up = (m @ bones["spine_05"].head) - (m @ bones["pelvis"].head)
    across = (m @ bones["thigh_l"].head) - (m @ bones["thigh_r"].head)
    return round(up.cross(across).normalized().z, 2)


def rises(rig, start, end):
    """Seconds into a getting up that the body stirs off the ground and that
    it is stood, by its pelvis."""
    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    heights = []
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        heights.append((rig.matrix_world @ rig.pose.bones["pelvis"].head).z)
    lying, stood = heights[0], heights[-1]
    stirs = next((n for n, h in enumerate(heights) if h > lying + 0.03), 0)
    up = next((n for n, h in enumerate(heights) if h >= lying + 0.97 * (stood - lying)), len(heights) - 1)
    return [round(stirs / fps, 3), round(up / fps, 3)]


def drift_taken_out(rig, start, end):
    """The pelvis kept over where it began, and where it went instead at even
    steps, in metres on the ground: the game moves the figure by it, so a
    body that falls two metres back lies where the figure is."""
    scene = bpy.context.scene
    pelvis = lambda: (rig.matrix_world @ rig.pose.bones["pelvis"].head).copy()
    scene.frame_set(start)
    first = pelvis()
    went = {}
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        went[frame] = pelvis() - first
    base = rig.location.copy()
    for frame, off in went.items():
        rig.location = (base.x - off.x, base.y - off.y, base.z)
        rig.keyframe_insert("location", index=0, frame=frame)
        rig.keyframe_insert("location", index=1, frame=frame)
    samples = []
    for n in range(SAMPLES):
        off = went[int(round(start + (end - start) * n / (SAMPLES - 1)))]
        samples.append([round(off.x, 3), round(off.y, 3)])
    return samples


# Two sequences from one origin, the one who does it and the one it is done
# to, named `<move>_a` and `<move>_v`.
PAIRED = ("takedown_", "shove_", "tackle_")


def paired(name):
    return name.startswith(PAIRED) and name.endswith(("_a", "_v"))


def root_travel(rig, start, end):
    """The root's place and turn about up at each frame, before `in_place`
    holds it still."""
    scene = bpy.context.scene
    travel = {}
    for frame in range(start, end + 1):
        scene.frame_set(frame)
        travel[frame] = (*rig.location, rig.rotation_euler.z)
    return travel


def carried_out(rig, travel, start, length, sized):
    """One of a pair put back on its root's travel, sized as the body is, then
    carried by its pelvis and that turn instead: the root keyed so the pelvis
    stays over the origin, unturned. What carried it at each frame to
    `length`, metres on the ground and degrees about up from the pair's
    origin, is what the game moves and turns the figure by, so the two of a
    pair line up; and the pelvis's height there."""
    import math

    scene = bpy.context.scene
    fps = scene.render.fps / scene.render.fps_base
    for frame, (x, y, z, turn) in travel.items():
        rig.location = (x * sized, y * sized, z * sized)
        rig.rotation_euler.z = turn
        rig.keyframe_insert("location", frame=frame)
        rig.keyframe_insert("rotation_euler", index=2, frame=frame)
    carrier, kept = {}, {}
    for frame, (*_, turn) in travel.items():
        scene.frame_set(frame)
        pelvis = rig.matrix_world @ rig.pose.bones["pelvis"].head
        off = rig.location.copy() - pelvis
        c, s = math.cos(-turn), math.sin(-turn)
        carrier[frame] = [round(pelvis.x, 3), round(pelvis.y, 3), round(math.degrees(turn), 2), round(pelvis.z, 3)]
        kept[frame] = (c * off.x - s * off.y, s * off.x + c * off.y, rig.location.z)
    for frame, place in kept.items():
        rig.location = place
        rig.rotation_euler.z = 0.0
        rig.keyframe_insert("location", frame=frame)
        rig.keyframe_insert("rotation_euler", index=2, frame=frame)
    last = start + round(length * fps)
    return [carrier[f] for f in sorted(carrier) if f <= last]


def high_at(rig, frame):
    """Metres the pelvis is over the ground."""
    bpy.context.scene.frame_set(frame)
    return round((rig.matrix_world @ rig.pose.bones["pelvis"].head).z, 3)


def borrowed(name, path):
    """A sequence made on another skeleton of the same bones, a mannequin's,
    put onto this one: each bone the two share is turned as the other's is,
    the pelvis set where the other's is with the other sized to this body,
    and the result keyed. The sets differ in their proportions by centimetres
    and in nothing a turn copied bone for bone would show."""
    objects, source = taken(name, path)
    launched = left_the_ground(source) if name.endswith("jump") else 0.0
    # And a landing from where it comes down: the set's begins with the last
    # of the fall, and played from there the figure hung falling on the
    # ground it had reached.
    if "land" in name:
        launched = came_down(source)
    # And a mantle from where the hands are on the ledge: the set's walks
    # up to it for 0.4 s first, from further off than a figure held by the
    # ledge is.
    if name == "mantle":
        launched = MANTLED_FROM
    start, end = (int(round(v)) for v in source.animation_data.action.frame_range)
    travel = root_travel(source, start, end) if paired(name) else None
    measured = in_place(source, source.animation_data.action, name)
    # A jump is played from where it leaves the ground: the game has the
    # figure rising from its first frame, and the set's jump spends its
    # first third of a second gathering, which it then did in the air.
    measured["start"] = round(measured["start"] + launched, 4)
    measured["length"] = round(max(measured["length"] - launched, 0.1), 4)
    start, end = (int(round(v)) for v in source.animation_data.action.frame_range)
    # Only of a sequence that holds a weapon is it asked where the hand is.
    of = held(name)
    measured["support"] = supported(source, start, end, of) if of else [0.0] * SAMPLES
    measured["swung"] = swung(source, start, end) if of else 0.0
    high = lambda rig: (rig.matrix_world @ rig.data.bones["pelvis"].head_local).z
    sized = high(armature) / high(source)
    source.scale = source.scale * sized
    bpy.context.view_layer.update()
    if travel:
        measured["carrier"] = carried_out(source, travel, start, measured["length"], sized)
    if "death" in name or name.startswith("getup") or paired(name):
        measured["heading"] = [heading(source, start), heading(source, end)]
    if name.startswith("getup"):
        measured["rises"] = rises(source, start, end)
    if "death" in name:
        measured["drift"] = drift_taken_out(source, start, end)
    armature.animation_data.action = None
    bpy.context.view_layer.update()
    for bone in armature.pose.bones:
        if bone.name not in source.pose.bones:
            continue
        turn = bone.constraints.new("COPY_ROTATION")
        turn.target, turn.subtarget = source, bone.name
        if bone.name == "pelvis":
            place = bone.constraints.new("COPY_LOCATION")
            place.target, place.subtarget = source, bone.name
    for o in bpy.context.selected_objects:
        o.select_set(False)
    armature.select_set(True)
    bpy.context.view_layer.objects.active = armature
    bpy.ops.object.mode_set(mode="POSE")
    bpy.ops.pose.select_all(action="SELECT")
    bpy.ops.nla.bake(
        frame_start=start,
        frame_end=end,
        only_selected=False,
        visual_keying=True,
        clear_constraints=True,
        use_current_action=False,
        bake_types={"POSE"},
    )
    bpy.ops.object.mode_set(mode="OBJECT")
    action = armature.animation_data.action
    action.name = name
    action.use_fake_user = True
    if "death" in name or name.startswith("getup") or paired(name):
        measured["faced"] = [faced(armature, start), faced(armature, end)]
    if paired(name):
        ends = start + round(measured["length"] * bpy.context.scene.render.fps / bpy.context.scene.render.fps_base)
        measured["high"] = [high_at(armature, start), high_at(armature, ends)]
    armature.animation_data.action = None
    # A bone the mannequin's sequence has scaled to nothing has no turn to
    # copy, and its keys come out as no number at all, which the exporter
    # will not write: such a bone is left at rest.
    import math

    unset = 0
    for curve in curves(action):
        rest = 1.0 if curve.data_path.endswith("scale") or (
            curve.data_path.endswith("rotation_quaternion") and curve.array_index == 0
        ) else 0.0
        for key in curve.keyframe_points:
            if not math.isfinite(key.co[1]):
                key.co[1] = key.handle_left[1] = key.handle_right[1] = rest
                unset += 1
        curve.update()
    if unset:
        print("fbx_to_glb:", name, unset, "keys of no number set to rest")
    for bone in armature.pose.bones:
        bone.matrix_basis.identity()
    sequences[name] = measured
    # The mannequin's own take went out with the file as a sequence nothing
    # plays, the size of the one made from it.
    theirs = source.animation_data.action
    for o in objects:
        bpy.data.objects.remove(o, do_unlink=True)
    bpy.data.actions.remove(theirs)


for other in motions[1:]:
    # `name=path` is a sequence borrowed from another skeleton.
    if "=" in os.path.basename(other) or "=" in other.split(os.sep)[0]:
        borrowed(*other.split("=", 1))
        continue
    name, path = called(other)
    objects, source = taken(name, path)
    name_action(source.animation_data.action, name)
    sequences[source.animation_data.action.name] = in_place(source, source.animation_data.action, name)
    for o in objects:
        bpy.data.objects.remove(o, do_unlink=True)
# The set carries a weapon across the body, thirteen degrees left standing
# and thirty-odd going ahead, and that is its carry and is left alone. What
# stepping aside or back adds to its gait's own, as much again walking left,
# is what the game takes back out: each such sequence keeps only its swing
# past the same gait going ahead, and every other sequence none.
for name, measured in sequences.items():
    ahead = name.rsplit("_", 1)[0]
    # Lyra names its going ahead too, `_f`.
    going_ahead = (sequences.get(ahead) or sequences.get(ahead + "_f") or {}).get("swung") if name.rsplit("_", 1)[-1] in WAYS else None
    measured["turned"] = round((measured.get("swung", 0.0) - going_ahead + 180.0) % 360.0 - 180.0, 1) if going_ahead is not None else 0.0
print("fbx_to_glb: sequences", sequences)
with open(os.path.splitext(out)[0] + ".json", "w") as f:
    json.dump({"sequences": sequences}, f, indent=1)
for action in bpy.data.actions:
    if action.use_fake_user:
        track = armature.animation_data.nla_tracks.new()
        track.name = action.name
        track.strips.new(action.name, int(action.frame_range[0]), action)
armature.animation_data.action = None

if os.environ.get("RENTEARTH_ANIM_ONLY") == "1":
    first_action = bpy.data.actions.get(first)
    if first_action is not None:
        for track in list(armature.animation_data.nla_tracks):
            if track.name == first:
                armature.animation_data.nla_tracks.remove(track)
        bpy.data.actions.remove(first_action)
        sequences.pop(first, None)
        with open(os.path.splitext(out)[0] + ".json", "w") as f:
            json.dump({"sequences": sequences}, f, indent=1)
    for o in list(bpy.context.scene.objects):
        if o is not armature:
            bpy.data.objects.remove(o, do_unlink=True)
    bpy.context.scene.render.fps, bpy.context.scene.render.fps_base = motion_fps
    bpy.ops.export_scene.gltf(
        filepath=out,
        export_format="GLB",
        export_animations=True,
        export_animation_mode="NLA_TRACKS",
        export_skins=True,
        export_morph=False,
        export_yup=True,
    )
    print("fbx_to_glb: wrote pack", out, os.path.getsize(out), "actions", len(sequences))
    sys.exit(0)

face_objects = imported(lambda: bpy.ops.import_scene.fbx(filepath=face_fbx, **dict(fbx, use_anim=False)))
face_names = [o.name for o in face_objects]
face = one_lod(face_objects)
for mesh in face:
    world = mesh.matrix_world.copy()
    mesh.parent = None
    mesh.matrix_world = world
    for modifier in list(mesh.modifiers):
        mesh.modifiers.remove(modifier)
    # Weights on bones the body also has (neck, head, spine) are kept, so the
    # face's neck bends with the body's; the facial rig's weights are folded
    # into the head. Pinned to the head entirely, the neck opened a seam.
    bones = {b.name for b in armature.data.bones}
    kept = {g.index: g.name for g in mesh.vertex_groups if g.name in bones}
    head = mesh.vertex_groups.get("head") or mesh.vertex_groups.new(name="head")
    for vertex in mesh.data.vertices:
        folded = sum(g.weight for g in vertex.groups if g.group not in kept)
        if folded > 0.0:
            head.add([vertex.index], folded, "ADD")
    for group in list(mesh.vertex_groups):
        if group.name not in bones:
            mesh.vertex_groups.remove(group)
    mesh.modifiers.new("Armature", "ARMATURE").object = armature
    mesh.parent = armature
    mesh.matrix_parent_inverse = armature.matrix_world.inverted()
for name in face_names:
    o = bpy.data.objects.get(name)
    if o is not None and o not in face:
        bpy.data.objects.remove(o, do_unlink=True)

import json

slots = json.load(open(os.path.join(texture_dir, "slots.json")))
images = {}


# Longest side of a texture in the game's file: Unreal's maps come at 4K and
# 16-bit, a 76 MB body normal alone, which is no use to a figure on screen.
MAX_TEXTURE = int(os.environ.get("RENTEARTH_TEXTURE_MAX", "2048"))


def image(name, normal):
    """A map at most MAX_TEXTURE on a side, as 8-bit: loaded or scaled, Blender
    holds it as floats and packs 16-bit, and the files grew rather than shrank.
    A normal map's green is flipped from Unreal's DirectX hand to glTF's."""
    if name not in images:
        import numpy

        src = bpy.data.images.load(os.path.join(texture_dir, name))
        w, h = src.size
        if max(w, h) > MAX_TEXTURE:
            scale = MAX_TEXTURE / max(w, h)
            w, h = max(1, int(w * scale)), max(1, int(h * scale))
            src.scale(w, h)
        pixels = numpy.empty(w * h * 4, dtype=numpy.float32)
        src.pixels.foreach_get(pixels)
        if normal:
            pixels[1::4] = 1.0 - pixels[1::4]
        img = bpy.data.images.new(os.path.splitext(name)[0], w, h, alpha=True, float_buffer=False)
        img.colorspace_settings.name = "Non-Color" if normal else "sRGB"
        img.pixels.foreach_set(pixels)
        img.file_format = "PNG"
        img.pack()
        bpy.data.images.remove(src)
        images[name] = img
    return images[name]


# Of the eye's UV square, how far from its middle the iris reaches. Unreal's
# eye shader draws the white, the ring round the iris and the iris's size by
# this distance, and the map holds the iris alone, filling the square: drawn
# as mapped, the whole eyeball was iris and the eyes two brown smears.
IRIS = float(os.environ.get("RENTEARTH_IRIS", "0.125"))
# The map is painted for Unreal's eye, lit through a cornea: as plain colour
# it is near black.
IRIS_GAIN = float(os.environ.get("RENTEARTH_IRIS_GAIN", "1.3"))
SCLERA = (0.62, 0.59, 0.57)
LIMBUS = (0.035, 0.025, 0.02)


# MetaHuman Creator's own DCC export's maps (RENTEARTH_DCC, which
# `export_fbx.sh` points at `source/metahuman/<name>/Maps`): its eye map is
# the whole eyeball, white and veins and iris, and it carries the lashes'
# strands, neither of which Unreal's material export gives.
DCC = os.environ.get("RENTEARTH_DCC", "")


def dcc_pixels(name, side):
    """One of the DCC export's maps as side x side x 4 floats, or None."""
    import numpy

    path = os.path.join(DCC, name)
    # Not there, or an LFS pointer not yet pulled.
    if not DCC or not os.path.isfile(path) or os.path.getsize(path) < 1024:
        return None
    src = bpy.data.images.load(path)
    if tuple(src.size) != (side, side):
        src.scale(side, side)
    pixels = numpy.empty(side * side * 4, dtype=numpy.float32)
    src.pixels.foreach_get(pixels)
    bpy.data.images.remove(src)
    return pixels.reshape(side, side, 4)


def head_image():
    """The head's skin from the DCC export, if there: Unreal's own map of it
    has the scalp and jaw greyed for the grooms it is drawn under, and stood
    a shade cooler than the neck it meets."""
    if "head" not in images:
        whole = dcc_pixels("Head_Basecolor.png", MAX_TEXTURE)
        if whole is None:
            images["head"] = None
        else:
            whole[..., 3] = 1.0
            img = bpy.data.images.new("Head_Basecolor", whole.shape[1], whole.shape[0], alpha=True, float_buffer=False)
            img.colorspace_settings.name = "sRGB"
            img.pixels.foreach_set(whole.reshape(-1))
            img.file_format = "PNG"
            img.pack()
            images["head"] = img
    return images["head"]


def eye_image(name):
    """The whole eyeball's colour: the DCC export's map of it, or without
    one the iris map drawn in at its size, a dark ring round it, and the
    white beyond, reddening toward the lids."""
    import numpy

    whole = dcc_pixels("Eyes_Color.png", min(MAX_TEXTURE, 1024))
    if whole is not None:
        whole[..., 3] = 1.0
        img = bpy.data.images.new(os.path.splitext(name)[0] + "_eye", whole.shape[1], whole.shape[0], alpha=True, float_buffer=False)
        img.colorspace_settings.name = "sRGB"
        img.pixels.foreach_set(whole.reshape(-1))
        img.file_format = "PNG"
        img.pack()
        return img

    src = bpy.data.images.load(os.path.join(texture_dir, name))
    w, h = src.size
    side = min(MAX_TEXTURE, 1024, max(w, h))
    if (w, h) != (side, side):
        src.scale(side, side)
    iris = numpy.empty(side * side * 4, dtype=numpy.float32)
    src.pixels.foreach_get(iris)
    iris = iris.reshape(side, side, 4)
    v, u = numpy.mgrid[0:side, 0:side].astype(numpy.float32)
    u, v = (u + 0.5) / side - 0.5, (v + 0.5) / side - 0.5
    off = numpy.sqrt(u * u + v * v)
    # Each texel reads the iris map as far out of it as it is out of the iris.
    at = lambda part: numpy.clip(((part * 0.5 / IRIS) + 0.5) * side, 0, side - 1).astype(numpy.int32)
    drawn = numpy.clip(iris[at(v), at(u), :3] * IRIS_GAIN, 0.0, 1.0)
    step = lambda low, high, x: numpy.clip((x - low) / (high - low), 0.0, 1.0)
    white = numpy.empty((side, side, 3), dtype=numpy.float32)
    veined = step(IRIS * 1.1, 0.5, off)
    # Darker and redder toward the lids, which shade it: the layers Unreal
    # lays over the eye for that carry no map and are left off.
    for c, (pale, flushed) in enumerate(zip(SCLERA, (0.30, 0.17, 0.15))):
        white[..., c] = pale + (flushed - pale) * veined
    ring = step(IRIS * 0.84, IRIS * 0.97, off) * (1.0 - step(IRIS * 1.0, IRIS * 1.12, off))
    out = numpy.ones((side, side, 4), dtype=numpy.float32)
    inside = (1.0 - step(IRIS * 0.97, IRIS * 1.04, off))[..., None]
    out[..., :3] = white * (1.0 - inside) + drawn * inside
    out[..., :3] = out[..., :3] * (1.0 - ring[..., None]) + numpy.array(LIMBUS, dtype=numpy.float32) * ring[..., None]
    img = bpy.data.images.new(os.path.splitext(name)[0] + "_eye", side, side, alpha=True, float_buffer=False)
    img.colorspace_settings.name = "sRGB"
    img.pixels.foreach_set(out.reshape(-1))
    img.file_format = "PNG"
    img.pack()
    bpy.data.images.remove(src)
    return img


def lash_material():
    """Eyelashes: the export carries their cards and no map for them, so the
    lashes are drawn here, fine strokes along each card thinning to its tip.
    Named as hair, which the game cuts out by its alpha."""
    import numpy

    side = 256
    v, u = numpy.mgrid[0:side, 0:side].astype(numpy.float32) / side
    strokes = numpy.abs(numpy.sin(u * numpy.pi * LASHES + numpy.sin(v * 3.0) * 1.5))
    alpha = numpy.clip((strokes - 0.35) * 3.0, 0.0, 1.0)
    # The DCC export's lashes, where there are any: their strands in its alpha.
    theirs = dcc_pixels("Eyelashes_Color.png", 1024)
    if theirs is not None:
        side = 1024
        alpha = numpy.clip(theirs[..., 3] * HAIR_GAIN, 0.0, 1.0)
    out = numpy.empty((side, side, 4), dtype=numpy.float32)
    out[..., :3] = numpy.array(HAIR_COLOR, dtype=numpy.float32) * 0.6
    out[..., 3] = alpha
    img = bpy.data.images.new("hair_eyelashes", side, side, alpha=True, float_buffer=False)
    img.colorspace_settings.name = "Non-Color"
    img.pixels.foreach_set(out.reshape(-1))
    img.file_format = "PNG"
    img.pack()
    m = bpy.data.materials.new("hair_eyelashes")
    m.use_nodes = True
    shader = m.node_tree.nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = 0.6
    tex = m.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = img
    m.node_tree.links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    m.node_tree.links.new(tex.outputs["Alpha"], shader.inputs["Alpha"])
    return m


def material(slot, maps):
    m = bpy.data.materials.new(slot)
    m.use_nodes = True
    nodes, links = m.node_tree.nodes, m.node_tree.links
    shader = nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = 0.6
    if slot.startswith("eye") and "color" in maps:
        # Wet, and without the iris's own relief: that map too fills the
        # square, and would emboss an iris across the white.
        shader.inputs["Roughness"].default_value = 0.3
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = eye_image(maps["color"])
        links.new(tex.outputs["Color"], shader.inputs["Base Color"])
        return m
    if "color" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = head_image() if slot.startswith("head_") else None
        tex.image = tex.image or image(maps["color"], False)
        links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    if "normal" in maps:
        tex = nodes.new("ShaderNodeTexImage")
        tex.image = image(maps["normal"], True)
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(tex.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    return m


def slot_of(name):
    """An FBX slot `head_LOD1_shader_shader.001` is Unreal's `head_LOD1_shader_shader`."""
    return name.split(".")[0]


def skin_of(mesh):
    """The slot a mesh's own skin is drawn with: the face's at the LOD kept."""
    keys = [k for k in slots if k.startswith(f"head_LOD{keep}_") or k.startswith("body_")]
    return next((k for k in keys if any(slot_of(s.material.name) == k for s in mesh.material_slots if s.material)), None)


HAIR_COLOR = [float(v) for v in os.environ.get("RENTEARTH_HAIR_COLOR", "0.035,0.022,0.015").split(",")]
# How much fuller hair is drawn than its strands cover. Unreal fills cards out
# with temporal accumulation; drawn as covered, the hair was see-through, the
# beard wispy, and thin strands flickered as the head moved.
HAIR_GAIN = float(os.environ.get("RENTEARTH_HAIR_GAIN", "2.5"))
# Strokes across the lashes' map.
LASHES = float(os.environ.get("RENTEARTH_LASHES", "40"))
lashes = None

for mesh in body + face:
    drop = []
    skin = skin_of(mesh)
    for index, slot in enumerate(mesh.material_slots):
        key = slot_of(slot.material.name) if slot.material else ""
        # FBX puts polygons whose material it lost under a default slot; on the
        # face that was the skin, and removing it left eyes and teeth floating.
        if key.startswith("Fbx Default Material") and skin:
            key = skin
        maps = slots.get(key, {})
        if maps:
            slot.material = material(key, maps)
        elif key.startswith("eyelashes_shader"):
            lashes = lashes or lash_material()
            slot.material = lashes
            maps = "drawn"
        else:
            drop.append(index)
        print("fbx_to_glb: slot", mesh.name, key, "->", maps or "removed")
    if drop:
        import bmesh

        bm = bmesh.new()
        bm.from_mesh(mesh.data)
        bmesh.ops.delete(bm, geom=[f for f in bm.faces if f.material_index in drop], context="FACES")
        bm.to_mesh(mesh.data)
        bm.free()

HAIR_SPREAD = int(os.environ.get("RENTEARTH_HAIR_SPREAD", "1"))
# Brows are a few dozen single hairs a card, where a head's cards hold locks:
# as fine as the rest they were a scatter of wires over bare skin. Each is
# its gain, and the texels its hairs are widened by.
FULLER = {"eyebrows": (2.0, 2)}
# And each brow hair is its own sliver of a card, so no map makes it wider
# than the sliver: the brow is laid again this many times, each a fraction of
# a millimetre off the last, as the hairs between those the cards carry.
BROW_LAYERS = int(os.environ.get("RENTEARTH_BROW_LAYERS", "4"))
BROW_APART = float(os.environ.get("RENTEARTH_BROW_APART", "0.0006"))


def hair_material(name, atlas):
    """The hair's colour, with the atlas's coverage channel as its alpha."""
    import numpy

    src = bpy.data.images.load(os.path.join(hair_dir, atlas))
    w, h = src.size
    if max(w, h) > MAX_TEXTURE:
        scale = MAX_TEXTURE / max(w, h)
        w, h = max(1, int(w * scale)), max(1, int(h * scale))
        src.scale(w, h)
    pixels = numpy.empty(w * h * 4, dtype=numpy.float32)
    src.pixels.foreach_get(pixels)
    coverage = pixels[0::4].reshape(h, w)
    gain, wider = FULLER.get(name, (1.0, 0))
    # A hair made texels wider at nearly its full cover: the spread below
    # fades by 0.6 a texel and is under the cut within three.
    for _ in range(wider):
        grown = coverage.copy()
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            grown = numpy.maximum(grown, numpy.roll(numpy.roll(coverage, dy, 0), dx, 1) * 0.92)
        coverage = grown
    for _ in range(HAIR_SPREAD):
        grown = coverage.copy()
        for dy, dx in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            grown = numpy.maximum(grown, numpy.roll(numpy.roll(coverage, dy, 0), dx, 1) * 0.6)
        coverage = grown
    coverage = numpy.clip(coverage * HAIR_GAIN * gain, 0.0, 1.0)
    out = numpy.empty_like(pixels)
    for c in range(3):
        out[c::4] = HAIR_COLOR[c]
    out[3::4] = coverage.reshape(-1)
    img = bpy.data.images.new(f"hair_{name}", w, h, alpha=True, float_buffer=False)
    img.colorspace_settings.name = "Non-Color"
    img.pixels.foreach_set(out)
    img.file_format = "PNG"
    img.pack()
    bpy.data.images.remove(src)
    m = bpy.data.materials.new(f"hair_{name}")
    m.use_nodes = True
    shader = m.node_tree.nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = 0.55
    tex = m.node_tree.nodes.new("ShaderNodeTexImage")
    tex.image = img
    m.node_tree.links.new(tex.outputs["Color"], shader.inputs["Base Color"])
    m.node_tree.links.new(tex.outputs["Alpha"], shader.inputs["Alpha"])
    return m


grooms = json.load(open(os.path.join(hair_dir, "hair.json"))) if os.path.isfile(os.path.join(hair_dir, "hair.json")) else {}
# Cards are pinned to the head as it stands at rest, where they were authored:
# pinned while the armature showed a sequence's first frame, they sat off the
# skull by however far that frame had moved the head.
armature.data.pose_position = "REST"
bpy.context.view_layer.update()
for name, groom in grooms.items():
    atlas = next((t for t in groom["textures"] if "Attribute" in t), None)
    objects = imported(lambda: bpy.ops.import_scene.fbx(filepath=os.path.join(hair_dir, groom["mesh"])))
    # UCX_ meshes are Unreal's collision hulls, not hair.
    meshes = [o for o in objects if o.type == "MESH" and not o.name.upper().startswith("UCX_")]
    for o in objects:
        if o not in meshes:
            bpy.data.objects.remove(o, do_unlink=True)
    material = hair_material(name, atlas) if atlas else None
    for mesh in meshes:
        if name == "eyebrows":
            import bmesh
            import math
            from mathutils import Vector

            bm = bmesh.new()
            bm.from_mesh(mesh.data)
            first = bm.verts[:] + bm.edges[:] + bm.faces[:]
            # In the mesh's own lengths, which the FBX import may scale.
            apart = BROW_APART / max(mesh.matrix_world.to_scale())
            for layer in range(BROW_LAYERS):
                turn = layer * 2.4
                laid = bmesh.ops.duplicate(bm, geom=first)["geom"]
                off = (mesh.matrix_world.to_3x3().inverted() @ Vector((math.cos(turn), 0.0, math.sin(turn)))).normalized()
                bmesh.ops.translate(bm, verts=[v for v in laid if isinstance(v, bmesh.types.BMVert)],
                                    vec=off * apart * (1 + layer // 2))
            bm.to_mesh(mesh.data)
            bm.free()
        world = mesh.matrix_world.copy()
        mesh.parent = armature
        mesh.parent_type = "BONE"
        mesh.parent_bone = "head"
        mesh.matrix_world = world
        if material:
            mesh.data.materials.clear()
            mesh.data.materials.append(material)
    print("fbx_to_glb: hair", name, [(o.name, len(o.data.polygons)) for o in meshes], "atlas", atlas)
armature.data.pose_position = "POSE"

print("fbx_to_glb:", os.path.basename(motion), "body", [(o.name, len(o.data.polygons)) for o in body],
      "face", [(o.name, len(o.data.polygons)) for o in face], "actions", [a.name for a in bpy.data.actions])
# The exporter times keys by the scene's rate, which the imports after the
# motion left at 25: the 30 fps clips played a fifth slow and wrapped out of
# step with the cycle the game was told of.
bpy.context.scene.render.fps, bpy.context.scene.render.fps_base = motion_fps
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
print("fbx_to_glb: wrote", out, os.path.getsize(out))
