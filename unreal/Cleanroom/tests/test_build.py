import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import build


class Tree(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.unreal = self.root / "unreal"
        host = self.unreal / build.HOST.name
        host.mkdir(parents=True)
        plugins = [{"Name": n, "Enabled": True} for n in ("A", "B", "C")]
        (host / build.UPROJECT).write_text(json.dumps({"EngineAssociation": "5.8", "Plugins": plugins}))
        self.plugin("A", ["B", "EnginePlugin"])
        self.plugin("B")
        self.plugin("C")

    def plugin(self, name, needs=()):
        source = self.unreal / name / "Source"
        source.mkdir(parents=True)
        (source / f"{name}.cpp").write_text(name)
        uplugin = {"Plugins": [{"Name": n, "Enabled": True} for n in needs]}
        (self.unreal / name / f"{name}.uplugin").write_text(json.dumps(uplugin))

    def engine(self, name, version):
        path = self.root / name / "Engine/Build/Build.version"
        path.parent.mkdir(parents=True)
        path.write_text(json.dumps(dict(zip(("MajorVersion", "MinorVersion", "PatchVersion"), version))))
        return self.root / name

    def test_the_closure_follows_only_plugins_of_this_tree(self):
        self.assertEqual(build.closure(["A"], self.unreal), ["A", "B"])
        with self.assertRaises(SystemExit):
            build.closure(["Missing"], self.unreal)

    def test_a_stage_holds_only_the_chosen_plugins(self):
        to = self.root / "stage"
        build.stage(["A", "B", "C"], "5.8", to, self.unreal)
        uproject = json.loads(build.stage(["B"], "5.9", to, self.unreal).read_text())
        self.assertEqual([p.name for p in (to / "Plugins").iterdir()], ["B"])
        self.assertEqual([p["Name"] for p in uproject["Plugins"]], ["B"])
        self.assertEqual(uproject["EngineAssociation"], "5.9")

    def test_a_restage_drops_removed_sources_and_keeps_build_output(self):
        to = self.root / "stage"
        build.stage(["B"], "5.8", to, self.unreal)
        built = to / "Plugins/B/Intermediate/x.o"
        built.parent.mkdir()
        built.write_text("")
        (self.unreal / "B/Source/B.cpp").unlink()
        build.stage(["B"], "5.8", to, self.unreal)
        self.assertTrue(built.exists())
        self.assertFalse((to / "Plugins/B/Source/B.cpp").exists())

    def test_an_engine_matches_the_version_asked_for(self):
        old, new = self.engine("old", (5, 8, 2)), self.engine("new", (5, 9, 0))
        with mock.patch.object(build, "engine_candidates", lambda _: [old, new]):
            self.assertEqual(build.find_engine("5.8.2"), (old, (5, 8, 2)))
            self.assertEqual(build.find_engine("5.9"), (new, (5, 9, 0)))
            with self.assertRaises(SystemExit):
                build.find_engine("5.8.4")

    def test_a_patch_version_looks_in_the_minor_versions_directory(self):
        with mock.patch.dict("os.environ", clear=False) as env:
            env.pop("KBVE_UE_ROOT", None)
            names = {str(p) for p in build.engine_candidates("5.8.2")}
        self.assertTrue(any(n.endswith("UE_5.8") for n in names), names)


class Repo(unittest.TestCase):
    def test_the_host_enables_every_plugin(self):
        uproject = json.loads((build.HOST / build.UPROJECT).read_text("utf-8"))
        self.assertEqual([p["Name"] for p in uproject["Plugins"] if p["Enabled"]], build.plugin_names())

    def test_a_ui_frame_needs_no_backend(self):
        self.assertEqual(build.closure(["KBVEUI"]), ["KBVEUI"])
        self.assertEqual(build.closure(["KBVESupabase"]), ["KBVESupabase", "KBVEUI"])


if __name__ == "__main__":
    unittest.main()
