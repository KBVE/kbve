# Run in the Moore RPG template's editor, headless:
#   MOORE_OUT=<folder> UnrealEditor-Cmd <MooreSRPGTemplate.uproject> -run=pythonscript -script=<this> -EnablePlugins=PythonScriptPlugin,GLTFExporter -nullrhi -unattended
# It writes each house's pieces as the example map places them, and the props in PROPS alone, with their meshes, materials and pictures, for bake/houses.mjs.
import json, os, unreal
OUT = os.environ["MOORE_OUT"]
WANT = ["BP_Peasant_House_Small_A", "BP_Peasant_House_Medium_A", "BP_Peasants_House_Medium_B", "BP_Peasants_House_Large_A", "BP_Peasants_House_Large_B", "BP_Blacksmith_A", "BP_Viking_Small_House_A", "BP_Viking_Medium_House_A", "BP_Inn", "BP_Viking_Longhouse_A", "BP_Merchants_House_Half_Timber_A", "BP_House_Full_Timber_A"]
EQUESTRIAN = "/Game/MRPGT/MedievalBuildings01/StaticMeshes/Miscellaneous/Equestrian_Accessories/"
PROPS = [EQUESTRIAN + "SM_Horse_Tie_A.SM_Horse_Tie_A", EQUESTRIAN + "SM_Trough_A.SM_Trough_A", "/Game/MRPGT/StaticMeshes/Fence/SM_Fence_C.SM_Fence_C", "/Game/MRPGT/StaticMeshes/Fence/SM_Fence_D.SM_Fence_D"]
for d in ["meshes", "textures"]: os.makedirs("%s/%s" % (OUT, d), exist_ok=True)
world = unreal.EditorLoadingAndSavingUtils.load_map("/Game/MRPGT/MedievalBuildings01/Maps/ExampleMap")
actors = unreal.get_editor_subsystem(unreal.EditorActorSubsystem).get_all_level_actors()
def tree(a):
    out = [a]
    for c in a.get_attached_actors(): out += tree(c)
    return out
def xf(t):
    return {"t": [t.translation.x, t.translation.y, t.translation.z], "r": [t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w], "s": [t.scale3d.x, t.scale3d.y, t.scale3d.z]}
houses, meshes, mats = {}, set(), set()
for name in WANT:
    a = next((x for x in actors if x.get_actor_label() == name or x.get_actor_label().startswith(name + "_") or x.get_actor_label().rstrip("0123456789") == name), None)
    if not a: unreal.log_warning("EXPORT missing " + name); continue
    root = xf(a.get_actor_transform())
    parts = []
    for b in tree(a):
        for c in b.get_components_by_class(unreal.StaticMeshComponent):
            m = c.static_mesh
            if not m or not c.is_visible(): continue
            def resolve(x):
                while x is not None and isinstance(x, unreal.MaterialInstanceDynamic):
                    x = x.get_editor_property("parent")
                return x
            ms = [resolve(x).get_path_name() if resolve(x) else None for x in c.get_materials()]
            ts = [xf(c.get_instance_transform(i, True)) for i in range(c.get_instance_count())] if isinstance(c, unreal.InstancedStaticMeshComponent) else [xf(c.get_world_transform())]
            for t in ts: parts.append({"mesh": m.get_path_name(), "mats": ms, "child": b.get_actor_label(), "component": c.get_name(), **t})
            meshes.add(m.get_path_name()); mats.update(x for x in ms if x)
    houses[name] = {"root": root, "parts": parts}
    unreal.log_warning("EXPORT house %s parts=%d" % (name, len(parts)))
# Single pieces, each as it stands on its own with its own materials.
ORIGIN = {"t": [0, 0, 0], "r": [0, 0, 0, 1], "s": [1, 1, 1]}
for p in PROPS:
    m = unreal.load_asset(p)
    if not m: unreal.log_warning("EXPORT missing " + p); continue
    ms = [x.material_interface.get_path_name() if x.material_interface else None for x in m.static_materials]
    houses[p.split(".")[-1]] = {"root": ORIGIN, "parts": [{"mesh": m.get_path_name(), "mats": ms, "child": "", "component": "", **ORIGIN}], "prop": True}
    meshes.add(m.get_path_name()); mats.update(x for x in ms if x)
    unreal.log_warning("EXPORT prop %s" % p)
o = unreal.GLTFExportOptions()
o.set_editor_property("export_uniform_scale", 0.01)
o.set_editor_property("bake_material_inputs", unreal.GLTFMaterialBakeMode.DISABLED)
for p in sorted(meshes):
    if os.path.exists("%s/meshes/%s.glb" % (OUT, p.split(".")[-1])): continue
    m = unreal.load_asset(p)
    unreal.GLTFExporter.export_to_gltf(m, "%s/meshes/%s.glb" % (OUT, p.split(".")[-1]), o, set())
lib = unreal.MaterialEditingLibrary
info = {}
textures = set()
for p in sorted(mats):
    mi = unreal.load_asset(p)
    row = {"textures": {}, "scalars": {}, "vectors": {}, "parent": None}
    if isinstance(mi, unreal.MaterialInstance):
        row["parent"] = mi.get_base_material().get_path_name()
        for n in lib.get_texture_parameter_names(mi):
            t = lib.get_material_instance_texture_parameter_value(mi, n)
            if t: row["textures"][str(n)] = t.get_path_name(); textures.add(t.get_path_name())
        for n in lib.get_scalar_parameter_names(mi):
            row["scalars"][str(n)] = lib.get_material_instance_scalar_parameter_value(mi, n)
        for n in lib.get_vector_parameter_names(mi):
            v = lib.get_material_instance_vector_parameter_value(mi, n)
            row["vectors"][str(n)] = [v.r, v.g, v.b, v.a]
    base = mi.get_base_material() if hasattr(mi, "get_base_material") else mi
    if isinstance(base, unreal.Material):
        for n in lib.get_texture_parameter_names(base):
            if str(n) in row["textures"]: continue
            t = lib.get_material_default_texture_parameter_value(base, n)
            if t: row["textures"][str(n)] = t.get_path_name(); textures.add(t.get_path_name())
        for n in lib.get_scalar_parameter_names(base):
            row["scalars"].setdefault(str(n), lib.get_material_default_scalar_parameter_value(base, n))
    info[p] = row
names = {}
for p in sorted(textures):
    if os.path.exists("%s/textures/%s.png" % (OUT, p.split(".")[-1])): names[p] = True; continue
    t = unreal.load_asset(p)
    task = unreal.AssetExportTask()
    task.object = t
    task.filename = "%s/textures/%s.png" % (OUT, p.split(".")[-1])
    task.automated = True
    task.replace_identical = True
    task.prompt = False
    task.exporter = unreal.TextureExporterPNG()
    names[p] = unreal.Exporter.run_asset_export_task(task)
json.dump({"houses": houses, "materials": info, "textures": names}, open(OUT + "/houses.json", "w"), indent=1)
unreal.log_warning("EXPORT done meshes=%d materials=%d textures=%d ok=%d" % (len(meshes), len(mats), len(textures), sum(1 for v in names.values() if v)))
