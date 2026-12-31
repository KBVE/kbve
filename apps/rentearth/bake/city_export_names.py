"""How a city piece is named, shared by city_export.py (in Unreal) and
city_to_game.py (outside it), so the layout finds the files the export wrote."""
import hashlib
import json


def piece_name(mesh_path):
    """`/Game/Mega_City/Meshes/Doors/SM_door_frame` is `doors__sm_door_frame`:
    unique where the pack has two SM_building_06 in two folders."""
    rel = mesh_path.split("/Meshes/", 1)[-1]
    return rel.replace("/", "__").lower()


def variant_name(mesh_path, materials):
    """A mesh wearing other materials than its own, named for which."""
    key = json.dumps(sorted((str(k), v) for k, v in materials.items()))
    return f"{piece_name(mesh_path)}__v{hashlib.sha1(key.encode()).hexdigest()[:6]}"
