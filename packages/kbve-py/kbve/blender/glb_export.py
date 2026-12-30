"""Export a rigged model for the game to draw live, lit the way the turntable
lights it: one .glb and a matcap beside it.

    kbve-blender-glb --blend dragon.blend --out dragon.glb \\
        --clip "idle=idle Pose:0:525" --clip fly=Fly_New:24:60 \\
        --clip "special=Idel_New:1:121+Flg 2:1:361" \\
        --borrow layers.blend --skin skin.jpg --uv UV_NO_mirror \\
        --texels 512 --tris 9000 --sun 4

--clip NAME=ACTION[:START:END][+OVER[:START:END]]
               one animation of the .glb, baked to plain keys from frame 0:
               a stretch of an action, or one with a part-body action laid
               over it as the turntable's --over does
--skin IMG     one colour texture for every material, read through --uv MAP;
               every other image the scene carries is left behind
--tris N       decimated to about this many triangles, weights and all
--outline W    an inverted hull W model units out, black and culled from the
               inside, as a mesh of its own the game can hide (0 for none)
--matcap       a white sphere lit by --sun and the world, seen from the
               turntable's camera, at <out>.matcap.png: what a surface facing
               each way looks like, so the game lights it as the sheets were;
               drawn at 1/MATCAP_SCALE of its light so a sun past white
               survives a PNG, and multiplied back by the game

<out>.json says the clips' lengths in seconds and the camera pitch the matcap
was drawn from.
"""

import argparse
import importlib.util
import json
import math
import os
import sys
import tempfile

import bmesh
import bpy


def load(name):
    # By path: Blender's python does not have this package on its path.
    here = os.path.dirname(os.path.abspath(__file__))
    spec = importlib.util.spec_from_file_location(name, os.path.join(here, f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def span(text):
    """``Action name:START:END`` or just the name; names may hold spaces."""
    parts = text.rsplit(":", 2)
    if len(parts) == 3:
        try:
            return parts[0], (float(parts[1]), float(parts[2]))
        except ValueError:
            pass
    return text, None


def parse_clip(text):
    name, _, rest = text.partition("=")
    if not name or not rest:
        raise SystemExit(f"--clip {text!r}: want NAME=ACTION[:START:END][+OVER[:START:END]]")
    base, _, over = rest.partition("+")
    return name, span(base), span(over) if over else None


def parse_args():
    p = argparse.ArgumentParser(prog="kbve-blender-glb")
    p.add_argument("--out", required=True, help=".glb to write")
    p.add_argument("--clip", action="append", default=[], help="NAME=ACTION[:START:END][+OVER[:START:END]]")
    p.add_argument("--borrow", default="", help=".blend to take missing actions from")
    p.add_argument("--step", type=int, default=2, help="frames between baked keys")
    p.add_argument("--skin", default="", help="colour texture for every material")
    p.add_argument("--uv", default="", help="UV map the skin is read through; the others are dropped")
    p.add_argument("--texels", type=int, default=512, help="skin shrunk to this square")
    p.add_argument("--tris", type=int, default=0, help="decimate to about this many triangles")
    p.add_argument("--outline", type=float, default=-1.0,
                   help="hull thickness in model units (default: 1/250 of its size; 0 for none)")
    p.add_argument("--sun", type=float, default=4.0, help="sun strength the matcap is lit by")
    p.add_argument("--ambient", type=float, default=None, help="world light, grey (default: the scene's)")
    p.add_argument("--pitch", type=float, default=30.0, help="camera degrees above level")
    p.add_argument("--matcap", type=int, default=256, help="matcap size in pixels (0 for none)")
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    a = p.parse_args(argv)
    if not a.clip:
        p.error("at least one --clip")
    a.clip = [parse_clip(c) for c in a.clip]
    return a


def rig_of(scene):
    rigs = [o for o in scene.objects if o.type == "ARMATURE"]
    if len(rigs) != 1:
        raise SystemExit(f"want one armature, found {[o.name for o in rigs]}")
    return rigs[0]


def bake(scene, rig, turntable, name, base, over, step):
    """The pose ``base`` (with ``over`` on top) takes over its stretch, keyed
    every ``step`` frames into an action of its own starting at frame 0."""
    action = bpy.data.actions[base[0]]
    stretch = base[1] or tuple(action.frame_range)
    if over:
        turntable.stack(scene, action, bpy.data.actions[over[0]], stretch, over[1])
    else:
        data = rig.animation_data_create()
        for track in list(data.nla_tracks):
            data.nla_tracks.remove(track)
        data.action = action
    start, end = int(stretch[0]), int(math.ceil(stretch[1]))
    bpy.ops.object.mode_set(mode="POSE")
    bpy.ops.pose.select_all(action="SELECT")
    bpy.ops.nla.bake(
        frame_start=start, frame_end=end, step=step, only_selected=False,
        visual_keying=True, clear_constraints=False, clear_parents=False,
        use_current_action=False, bake_types={"POSE"})
    bpy.ops.object.mode_set(mode="OBJECT")
    baked = rig.animation_data.action
    baked.name = name
    baked.use_fake_user = True
    for curve in baked_curves(baked):
        for key in curve.keyframe_points:
            key.co.x -= start
            key.handle_left.x -= start
            key.handle_right.x -= start
    return baked, (end - start) / scene.render.fps


def baked_curves(action):
    # Layered actions (4.4 on) keep their curves in a channelbag per slot.
    if hasattr(action, "layers") and action.layers:
        for layer in action.layers:
            for strip in layer.strips:
                for bag in strip.channelbags:
                    yield from bag.fcurves
        return
    yield from action.fcurves


def lay_out(rig, clips):
    """Each clip a muted track of its own, named for it: how the exporter
    writes one animation a track."""
    data = rig.animation_data_create()
    data.action = None
    for track in list(data.nla_tracks):
        data.nla_tracks.remove(track)
    for name, action in clips:
        track = data.nla_tracks.new()
        track.name = name
        track.strips.new(name, 0, action)
        track.mute = True


def roughness_of(material):
    for node in material.node_tree.nodes:
        if node.type == "BSDF_PRINCIPLED":
            return node.inputs["Roughness"].default_value
    return 0.5


def skin(mesh, path, uv, texels):
    """One material for every slot: the skin, nearest, through ``uv``."""
    if uv:
        for layer in [layer for layer in mesh.data.uv_layers if layer.name != uv]:
            mesh.data.uv_layers.remove(layer)
    image = bpy.data.images.load(os.path.abspath(path), check_existing=False)
    image.scale(texels, texels)
    # Saved and packed as PNG: the exporter keeps a JPEG source a JPEG, and
    # the game has no decoder for one.
    image.filepath_raw = os.path.join(tempfile.mkdtemp(), "skin.png")
    image.file_format = "PNG"
    image.save()
    image.pack()
    rough = roughness_of(mesh.data.materials[0]) if mesh.data.materials else 0.5
    material = bpy.data.materials.new("skin")
    material.use_nodes = True
    tree = material.node_tree
    bsdf = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Roughness"].default_value = rough
    tex = tree.nodes.new("ShaderNodeTexImage")
    tex.image = image
    tex.interpolation = "Closest"
    tree.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
    mesh.data.materials.clear()
    mesh.data.materials.append(material)
    for poly in mesh.data.polygons:
        poly.material_index = 0
    return material


def decimate(mesh, tris):
    have = sum(len(p.vertices) - 2 for p in mesh.data.polygons)
    if not tris or tris >= have:
        return have
    cut = mesh.modifiers.new("decimate", "DECIMATE")
    cut.ratio = tris / have
    with bpy.context.temp_override(object=mesh, active_object=mesh):
        bpy.ops.object.modifier_move_to_index(modifier=cut.name, index=0)
        bpy.ops.object.modifier_apply(modifier=cut.name)
    return sum(len(p.vertices) - 2 for p in mesh.data.polygons)


def outline(scene, mesh, width):
    """A copy pushed out along its normals and turned inside out: drawn
    culled, only its far side shows, as a rim round the silhouette."""
    hull = mesh.copy()
    hull.data = mesh.data.copy()
    hull.name = hull.data.name = f"{mesh.name}_outline"
    scene.collection.objects.link(hull)
    body = bmesh.new()
    body.from_mesh(hull.data)
    body.normal_update()
    for vert in body.verts:
        vert.co += vert.normal * width
    bmesh.ops.reverse_faces(body, faces=body.faces)
    body.to_mesh(hull.data)
    body.free()
    ink = bpy.data.materials.new("outline")
    ink.use_nodes = True
    ink.use_backface_culling = True
    bsdf = next(n for n in ink.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (0, 0, 0, 1)
    bsdf.inputs["Roughness"].default_value = 1.0
    hull.data.materials.clear()
    hull.data.materials.append(ink)
    for poly in hull.data.polygons:
        poly.material_index = 0
    return hull


MATCAP_SCALE = 8.0


def matcap(pixel, path, size, pitch, sun_strength, world, rough):
    """The turntable's light on a white ball, from its camera. The sun is
    turned as the turntable turns it in the camera's frame; the world is the
    model's own, so ambient matches too."""
    scene = bpy.data.scenes.new("matcap")
    scene.world = world.copy()
    background = scene.world.node_tree.nodes.get("Background") if scene.world.node_tree else None
    if background is not None:
        background.inputs["Strength"].default_value /= MATCAP_SCALE
    pixel.setup(scene, size)
    mesh = bpy.data.meshes.new("ball")
    ball = bpy.data.objects.new("ball", mesh)
    scene.collection.objects.link(ball)
    body = bmesh.new()
    bmesh.ops.create_uvsphere(body, u_segments=96, v_segments=48, radius=1.0)
    for face in body.faces:
        face.smooth = True
    body.to_mesh(mesh)
    body.free()
    white = bpy.data.materials.new("white")
    white.use_nodes = True
    bsdf = next(n for n in white.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
    bsdf.inputs["Base Color"].default_value = (1, 1, 1, 1)
    bsdf.inputs["Roughness"].default_value = rough
    mesh.materials.append(white)

    camera_data = bpy.data.cameras.new("matcap")
    camera_data.type = "ORTHO"
    camera_data.ortho_scale = 2.0
    camera = bpy.data.objects.new("matcap", camera_data)
    scene.collection.objects.link(camera)
    tilt = math.radians(pitch)
    camera.location = (0, -4 * math.cos(tilt), 4 * math.sin(tilt))
    camera.rotation_euler = (math.radians(90) - tilt, 0, 0)
    scene.camera = camera
    sun = bpy.data.objects.new("matcap_sun", bpy.data.lights.new("matcap_sun", "SUN"))
    sun.data.energy = sun_strength / MATCAP_SCALE
    sun.rotation_euler = (math.radians(40), 0, math.radians(-35))
    scene.collection.objects.link(sun)
    scene.render.filepath = path
    bpy.ops.render.render(write_still=True, scene=scene.name)
    bpy.data.scenes.remove(scene)


def main():
    a = parse_args()
    pixel = load("pixel")
    turntable = load("turntable")
    scene = bpy.context.scene
    rig = rig_of(scene)
    meshes = [o for o in scene.objects if o.type == "MESH" and o.visible_get()]
    for o in list(scene.objects):
        if o.type not in ("ARMATURE", "MESH") or (o.type == "MESH" and o not in meshes):
            bpy.data.objects.remove(o, do_unlink=True)
    if a.ambient is not None and scene.world and scene.world.node_tree:
        background = scene.world.node_tree.nodes["Background"]
        background.inputs["Color"].default_value = (1, 1, 1, 1)
        background.inputs["Strength"].default_value = a.ambient

    wanted = [base[0] for _, base, _ in a.clip] + [over[0] for _, _, over in a.clip if over]
    if a.borrow:
        turntable.borrow(a.borrow, wanted)
    bpy.context.view_layer.objects.active = rig
    rig.select_set(True)
    baked, lengths = [], {}
    for name, base, over in a.clip:
        action, seconds = bake(scene, rig, turntable, name, base, over, a.step)
        baked.append((name, action))
        lengths[name] = round(seconds, 4)
    lay_out(rig, baked)
    for action in [x for x in bpy.data.actions if x not in {b for _, b in baked}]:
        bpy.data.actions.remove(action)

    rough = roughness_of(meshes[0].data.materials[0]) if meshes[0].data.materials else 0.5
    count = {mesh: sum(len(p.vertices) - 2 for p in mesh.data.polygons) for mesh in meshes}
    total = sum(count.values())
    tris = 0
    for mesh in meshes:
        if a.skin:
            skin(mesh, a.skin, a.uv, a.texels)
        tris += decimate(mesh, a.tris * count[mesh] // total if a.tris else 0)
    # The materials the skin replaced, and the normal and bump maps they held.
    bpy.data.orphans_purge(do_recursive=True)

    size = max(max(o.dimensions) for o in meshes)
    width = size / 250 if a.outline < 0 else a.outline
    hulls = [outline(scene, mesh, width) for mesh in meshes] if width > 0 else []

    for o in scene.objects:
        o.select_set(o in (rig, *meshes, *hulls))
    bpy.ops.export_scene.gltf(
        filepath=os.path.abspath(a.out),
        export_format="GLB",
        use_selection=True,
        export_apply=False,
        export_yup=True,
        export_texcoords=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        export_skins=True,
        export_animations=True,
        export_animation_mode="NLA_TRACKS",
        export_anim_slide_to_zero=True,
        export_optimize_animation_size=True,
        export_force_sampling=False,
    )

    stem = os.path.splitext(a.out)[0]
    if a.matcap:
        matcap(pixel, os.path.abspath(stem + ".matcap.png"), a.matcap, a.pitch, a.sun,
               scene.world, rough)
    with open(stem + ".json", "w") as f:
        json.dump({
            "clips": lengths,
            "fps": scene.render.fps / scene.render.fps_base,
            "pitch": a.pitch,
            "matcap_scale": MATCAP_SCALE,
            "tris": tris,
            "outline": round(width, 4),
            "size": round(size, 3),
        }, f, indent=1)


if __name__ == "__main__":
    main()
