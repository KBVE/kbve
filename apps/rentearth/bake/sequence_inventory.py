"""Every level sequence under a pack's folder as data: its length, frame
rate, and for each binding (a spawnable, a possessable, the camera cuts)
which tracks it carries and over what frames, and a transform track's keys,
so a door's slide and a camera's path can be played back elsewhere. Unreal editor Python, as a commandlet.

RENTEARTH_SEQ_ROOT   folder to read (default /Game/Space_cantina/Sequence)
RENTEARTH_SEQ_OUT    the sequences.json to write
"""
import json
import os

import unreal

ROOT = os.environ.get("RENTEARTH_SEQ_ROOT", "/Game/Space_cantina/Sequence")
OUT = os.environ["RENTEARTH_SEQ_OUT"]
TAG = "RENTEARTH_SEQ"


def tracks(of):
    out = []
    for track in of.get_tracks():
        sections = []
        for section in track.get_sections():
            try:
                sections.append([section.get_start_frame(), section.get_end_frame()])
            except Exception:
                sections.append(None)
        record = {"class": track.get_class().get_name(), "name": str(track.get_display_name()), "sections": sections}
        if isinstance(track, unreal.MovieScene3DTransformTrack):
            record["keys"] = keys(track)
        out.append(record)
    return out


def keys(track):
    """Per channel (location x y z, rotation, scale), its keys as frame and value."""
    out = {}
    for section in track.get_sections():
        for channel in section.get_all_channels():
            name = str(channel.get_name())
            out[name] = [[key.get_time().frame_number.value, round(key.get_value(), 4)] for key in channel.get_keys()]
    return out


def describe(sequence):
    rate = sequence.get_display_rate()
    bindings = []
    for binding in sequence.get_bindings():
        bindings.append({
            "name": str(binding.get_display_name()),
            "tracks": tracks(binding),
            "children": [str(child.get_display_name()) for child in binding.get_child_possessables()],
        })
    return {
        "frames": [sequence.get_playback_start(), sequence.get_playback_end()],
        "rate": [rate.numerator, rate.denominator],
        "master": tracks(sequence),
        "bindings": bindings,
    }


def run():
    registry = unreal.AssetRegistryHelpers.get_asset_registry()
    found, failed = {}, []
    for d in registry.get_assets_by_path(ROOT, recursive=True):
        if str(d.asset_class_path.asset_name) != "LevelSequence":
            continue
        package = str(d.package_name)
        try:
            found[package] = describe(unreal.load_asset(package))
        except Exception as error:
            failed.append(package)
            unreal.log_warning(f"{TAG} failed {package}: {error}")
    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    with open(OUT, "w") as out:
        json.dump({"root": ROOT, "sequences": found}, out, indent=1, sort_keys=True)
    unreal.log(f"{TAG} sequences {len(found)}, failed {len(failed)}")
    unreal.log(f"{TAG} exit {0 if not failed else 1}")


run()
