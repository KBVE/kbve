import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import check

SUL = "KBVE Plugin License\n"


class Plugins(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.unreal = Path(tmp.name)

    def plugin(self, name="Good", version="1.2.3", license=SUL, files=None, **descriptor):
        d = self.unreal / name
        d.mkdir()
        fields = {
            "Version": 1002003,
            "VersionName": "1.2.3",
            "SupportURL": f"https://kbve.com/project/{name.lower()}/",
        }
        (d / f"{name}.uplugin").write_text(json.dumps(fields | descriptor))
        (d / "version.toml").write_text(f'version = "{version}"\n')
        if license is not None:
            (d / "LICENSE").write_bytes(license.encode())
        for rel, text in (files or {}).items():
            (d / rel).parent.mkdir(parents=True, exist_ok=True)
            (d / rel).write_text(text)
        return d

    def problems(self, mirrors={}):
        return list(check.check(self.unreal, mirrors, SUL.encode()))

    def test_a_plugin_that_holds_the_baseline_passes(self):
        self.plugin()
        self.assertEqual(self.problems(), [])

    def test_the_host_project_is_not_held_to_a_plugins_baseline(self):
        (self.unreal / check.HOST).mkdir()
        self.assertEqual(self.problems(), [])

    def test_a_missing_or_empty_license_fails(self):
        self.plugin(license=None)
        self.plugin("Empty", license="\n")
        self.assertEqual(self.problems(), ["Empty: no LICENSE", "Good: no LICENSE"])

    def test_a_third_party_license_does_not_stand_in(self):
        self.plugin(license=None, files={"ThirdParty/lib/LICENSE": "BSD"})
        self.assertEqual(self.problems(), ["Good: no LICENSE"])

    def test_a_kbve_plugin_carries_the_sul_exactly(self):
        self.plugin(license="MIT License\n")
        self.plugin("Trailing", license=SUL + "\n")
        differs = f"LICENSE differs from {check.SUL.as_posix()}"
        self.assertEqual(self.problems(), [f"Good: {differs}", f"Trailing: {differs}"])

    def test_a_third_party_plugin_keeps_its_own_license(self):
        check.THIRD_PARTY.add("Upstream")
        self.addCleanup(check.THIRD_PARTY.discard, "Upstream")
        self.plugin("Upstream", license="Apache License\n", SupportURL="https://example.com/")
        self.assertEqual(self.problems(), [])

    def test_an_unsettled_plugin_passes_until_it_is_licensed(self):
        check.UNLICENSED["Unsettled"] = "why"
        self.addCleanup(check.UNLICENSED.pop, "Unsettled")
        d = self.plugin("Unsettled", license=None)
        self.assertEqual(self.problems(), [])
        (d / "LICENSE").write_text("MIT License")
        self.assertEqual(self.problems(), ["Unsettled: has a LICENSE, so drop it from UNLICENSED"])

    def test_a_version_that_differs_fails(self):
        self.plugin(version="1.2.4")
        self.assertEqual(
            self.problems(),
            [
                "Good: VersionName '1.2.3' differs from version.toml '1.2.4'",
                "Good: Version 1002003 should be 1002004 for version.toml '1.2.4'",
            ],
        )

    def test_a_version_that_does_not_fit_the_number_fails(self):
        for bad in ("1.2", "1.1000.0", "1.2.3-rc1"):
            with self.subTest(bad), self.assertRaises(ValueError):
                check.version_number(bad)
        self.plugin(version="1.2", VersionName="1.2")
        self.assertEqual(self.problems(), ["Good: version.toml '1.2' is not x.y.z with each part under 1000"])

    def test_a_later_version_is_a_larger_number(self):
        order = ["0.1.0", "0.1.1", "0.2.0", "0.10.0", "1.0.0", "1.0.999", "2.1.0"]
        numbers = [check.version_number(v) for v in order]
        self.assertEqual(numbers, sorted(set(numbers)))

    def test_a_held_version_passes_until_it_is_tied(self):
        check.VERSION_HELD["Held"] = "why"
        self.addCleanup(check.VERSION_HELD.pop, "Held")
        d = self.plugin("Held", Version=1)
        self.assertEqual(self.problems(), [])
        path = d / "Held.uplugin"
        path.write_text(path.read_text().replace('"Version": 1,', '"Version": 1002003,'))
        self.assertEqual(self.problems(), ["Held: Version follows version.toml, so drop it from VERSION_HELD"])

    def test_support_points_at_the_project_page_until_the_plugin_is_published(self):
        page, repo = "https://kbve.com/project/good/", "https://kbve.com/git/kbve/unreal-good/"
        mirrors = {"Good": "unreal-good"}
        path = self.plugin() / "Good.uplugin"
        self.assertEqual(self.problems(), [])
        self.assertEqual(self.problems(mirrors), [f"Good: SupportURL {page!r} should be {repo}"])
        path.write_text(path.read_text().replace(page, repo))
        self.assertEqual(self.problems(mirrors), [])
        self.assertEqual(self.problems(), [f"Good: SupportURL {repo!r} should be {page}"])

    def test_the_mirror_list_names_only_plugins(self):
        path = self.unreal / "public.toml"
        path.write_text(
            '[[mirror]]\nrepo = "proto"\npath = "schemas/proto"\n'
            '[[mirror]]\nrepo = "unreal-good"\npath = "unreal/Good"\n'
            '[[mirror]]\nrepo = "unreal-other"\npath = "packages/unreal/Other"\n'
        )
        self.assertEqual(check.published(path, Path("unreal")), {"Good": "unreal-good"})
        self.assertEqual(check.published(path, Path("packages/unreal")), {"Other": "unreal-other"})

    def test_a_missing_manifest_fails(self):
        (self.plugin() / "version.toml").unlink()
        self.assertEqual(self.problems(), ["Good: no version.toml"])

    def test_an_old_url_fails_wherever_it_is(self):
        self.plugin(files={"README.md": "a\nhttps://GitLab.com/kbve/kbve", "Source/A.h": "gitlab.com:KBVE/x"})
        self.assertEqual([p.split(": ")[1] for p in self.problems()], ["README.md:2", "Source/A.h:1"])

    def test_other_urls_and_third_party_sources_pass(self):
        self.plugin(
            files={
                "README.md": "https://kbve.com/git/kbve/x\nhttps://github.com/KBVE/kbve\nhttps://gitlab.com/kbve-other/x",
                "ThirdParty/lib/a.h": "https://gitlab.com/KBVE/x",
            }
        )
        self.assertEqual(self.problems(), [])

    def test_a_mover_cvar_sits_under_the_shipping_guard(self):
        cvar = 'static FAutoConsoleVariableRef C(TEXT("a"), G);\n'
        guarded = f"#if !UE_BUILD_SHIPPING\n{cvar}#if FOO\n{cvar}#endif\n#endif\n"
        self.plugin("KBVEMover", files={"Source/A.cpp": guarded})
        self.assertEqual(self.problems(), [])
        for bad in (
            cvar,
            f"#if UE_BUILD_SHIPPING\n{cvar}#endif\n",
            f"#if !UE_BUILD_SHIPPING || FOO\n{cvar}#endif\n",
            f"#if !UE_BUILD_SHIPPING\n#else\n{cvar}#endif\n",
            f"{guarded}{cvar}",
        ):
            (self.unreal / "KBVEMover/Source/A.cpp").write_text(bad)
            with self.subTest(bad):
                self.assertEqual(len(self.problems()), 1)


class Main(unittest.TestCase):
    """The command over a repository laid out in a temp folder."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = Path(tmp.name)

    def write(self, path, text):
        (self.repo / path).parent.mkdir(parents=True, exist_ok=True)
        (self.repo / path).write_text(text)

    def run_main(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                code = check.main(list(args), repo=self.repo)
            except SystemExit as stop:
                code = stop.code
        return code, out.getvalue(), err.getvalue()

    def test_the_default_root_is_skipped_while_it_is_not_in_the_checkout(self):
        code, out, _ = self.run_main()
        self.assertEqual(code, 0)
        self.assertIn("unreal/: skipped, it is not in this checkout", out)

    def test_a_root_that_was_asked_for_has_to_be_a_folder_of_the_repository(self):
        code, _, err = self.run_main("--root", "packages/unreal")
        self.assertEqual(code, 2)
        self.assertIn("packages/unreal/ is not a folder", err)
        code, _, err = self.run_main("--root", "..")
        self.assertEqual(code, 2)
        self.assertIn("is outside the repository", err)

    def test_a_root_is_held_to_the_license_and_mirror_list_of_the_repository(self):
        self.write(check.SUL, SUL)
        self.write(check.MIRRORS, '[[mirror]]\nrepo = "unreal-good"\npath = "packages/unreal/Good"\n')
        descriptor = {"Version": 1002003, "VersionName": "1.2.3", "SupportURL": "https://kbve.com/git/kbve/unreal-good/"}
        self.write("packages/unreal/Good/Good.uplugin", json.dumps(descriptor))
        self.write("packages/unreal/Good/version.toml", 'version = "1.2.3"\n')
        self.write("packages/unreal/Good/LICENSE", SUL)
        self.assertEqual(self.run_main("--root", "packages/unreal"), (0, "packages/unreal/: every plugin holds the baseline\n", ""))
        self.write("packages/unreal/Good/LICENSE", "MIT License\n")
        self.assertEqual(
            self.run_main("--root", "packages/unreal"),
            (1, f"Good: LICENSE differs from {check.SUL.as_posix()}\n", ""),
        )


if __name__ == "__main__":
    unittest.main()
