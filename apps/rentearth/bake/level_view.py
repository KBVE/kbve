"""A level as Unreal draws it, from four corners and above, to set beside
render_bake.py's view of the bake. Editor Python in a windowed editor:

    UnrealEditor <project> -ExecCmds="py level_view.py" -windowed ...

RENTEARTH_VIEW_LEVEL  level to open
RENTEARTH_VIEW_OUT    folder for unreal_*.png
RENTEARTH_VIEW_EV    manual exposure bias, as the capture cannot adapt
RENTEARTH_VIEW_SKIP   comma-separated words; actors whose mesh path holds one
                      are left out of the framing (default skysphere,planet)
"""
import os

import unreal

LEVEL = os.environ["RENTEARTH_VIEW_LEVEL"]
OUT = os.environ["RENTEARTH_VIEW_OUT"]
SKIP = os.environ.get("RENTEARTH_VIEW_SKIP", "skysphere,planet").lower().split(",")
TAG = "RENTEARTH_VIEW"
EXPOSURE = float(os.environ.get("RENTEARTH_VIEW_EV", "5"))
SETTLE = 900
VIEWS = {
    "iso_ne": (1, 1, 0.7), "iso_nw": (-1, 1, 0.7),
    "iso_se": (1, -1, 0.7), "iso_sw": (-1, -1, 0.7),
    "above": (0.01, 0.01, 1),
}


def framed(world):
    lo, hi = [1e12] * 3, [-1e12] * 3
    for actor in unreal.GameplayStatics.get_all_actors_of_class(world, unreal.Actor):
        for mesh in actor.get_components_by_class(unreal.StaticMeshComponent):
            asset = mesh.get_editor_property("static_mesh")
            if asset is None or any(w and w in asset.get_path_name().lower() for w in SKIP):
                continue
            if isinstance(mesh, unreal.InstancedStaticMeshComponent):
                spots = [mesh.get_instance_transform(i, True).translation for i in range(mesh.get_instance_count())]
            else:
                spots = [mesh.get_world_location()]
            for at in spots:
                for k, v in enumerate((at.x, at.y, at.z)):
                    lo[k], hi[k] = min(lo[k], v), max(hi[k], v)
    return lo, hi


class Shooter:
    def __init__(self):
        unreal.get_editor_subsystem(unreal.LevelEditorSubsystem).load_level(LEVEL)
        self.world = unreal.get_editor_subsystem(unreal.UnrealEditorSubsystem).get_editor_world()
        lo, hi = framed(self.world)
        self.middle = unreal.Vector(*[(a + b) / 2 for a, b in zip(lo, hi)])
        self.reach = max(sum((b - a) ** 2 for a, b in zip(lo, hi)) ** 0.5, 2000.0)
        unreal.log(f"{TAG} bounds {[round(v) for v in lo]} to {[round(v) for v in hi]}")
        self.target = unreal.RenderingLibrary.create_render_target2d(
            self.world, 1600, 900, unreal.TextureRenderTargetFormat.RTF_RGBA8)
        self.capture = unreal.EditorLevelLibrary.spawn_actor_from_class(unreal.SceneCapture2D, self.middle)
        part = self.capture.capture_component2d
        part.set_editor_property("texture_target", self.target)
        part.set_editor_property("capture_source", unreal.SceneCaptureSource.SCS_FINAL_TONE_CURVE_HDR)
        part.set_editor_property("capture_every_frame", True)
        part.set_editor_property("fov_angle", 54.4)
        part.set_editor_property("always_persist_rendering_state", True)
        look = part.get_editor_property("post_process_settings")
        for key, value in (("auto_exposure_method", unreal.AutoExposureMethod.AEM_MANUAL),
                           ("auto_exposure_apply_physical_camera_exposure", False),
                           ("auto_exposure_bias", EXPOSURE)):
            look.set_editor_property("override_" + key, True)
            look.set_editor_property(key, value)
        part.set_editor_property("post_process_settings", look)
        part.set_editor_property("show_flag_settings", [
            unreal.EngineShowFlagsSetting(show_flag_name=flag, enabled=False)
            for flag in ("DepthOfField", "Bloom", "Fog", "VolumetricFog", "LensFlares")])
        self.queue = list(VIEWS.items())
        self.ticks = 0
        os.makedirs(OUT, exist_ok=True)
        self.handle = unreal.register_slate_post_tick_callback(self.tick)

    def aim(self, way):
        length = sum(c * c for c in way) ** 0.5
        eye = self.middle + unreal.Vector(*[c / length * self.reach * 0.85 for c in way])
        turn = unreal.MathLibrary.find_look_at_rotation(eye, self.middle)
        self.capture.set_actor_location_and_rotation(eye, turn, False, False)

    def tick(self, _dt):
        self.ticks += 1
        if self.ticks == 1:
            self.aim(self.queue[0][1])
        if self.ticks > 1:
            self.capture.capture_component2d.capture_scene()
        if self.ticks < SETTLE:
            return
        name, _ = self.queue.pop(0)
        unreal.RenderingLibrary.export_render_target(self.world, self.target, OUT, f"unreal_{name}.png")
        unreal.log(f"{TAG} wrote unreal_{name}.png")
        if self.queue:
            self.aim(self.queue[0][1])
            self.ticks = SETTLE - 300
            return
        unreal.unregister_slate_post_tick_callback(self.handle)
        unreal.log(f"{TAG} exit 0")
        unreal.SystemLibrary.quit_editor()


Shooter()
