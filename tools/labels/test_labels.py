import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("labels", HERE / "labels.py")
labels = importlib.util.module_from_spec(spec)
spec.loader.exec_module(labels)


def block(**fields):
    lines = ["[[label]]"]
    for key, value in fields.items():
        if isinstance(value, list):
            value = "[" + ", ".join('"%s"' % v for v in value) + "]"
        else:
            value = '"%s"' % value
        lines.append("%s = %s" % (key, value))
    return "\n".join(lines) + "\n"


def ok(name="a", **over):
    fields = {"name": name, "color": "#112233", "description": "d"}
    fields.update(over)
    return fields


class CheckTests(unittest.TestCase):
    def check(self, *blocks):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            path = Path(tmp) / "labels.toml"
            path.write_text("\n".join(blocks))
            return labels.check_labels(path)

    def assertError(self, result, fragment):
        code, msgs = result
        self.assertEqual(code, 1, msgs)
        self.assertTrue(any(fragment in m for m in msgs), msgs)

    def test_real_file_is_clean(self):
        code, msgs = labels.check_labels(HERE / "labels.toml")
        self.assertEqual(code, 0, msgs)

    def test_valid_minimal(self):
        code, _ = self.check(block(**ok()))
        self.assertEqual(code, 0)

    def test_missing_name(self):
        self.assertError(
            self.check(block(color="#112233", description="d")),
            "missing required field 'name'",
        )

    def test_missing_color(self):
        self.assertError(
            self.check(block(name="a", description="d")),
            "missing required field 'color'",
        )

    def test_missing_description(self):
        self.assertError(
            self.check(block(name="a", color="#112233")),
            "missing required field 'description'",
        )

    def test_bad_color(self):
        for bad in ("112233", "#123", "#gggggg", "#1122334"):
            with self.subTest(bad=bad):
                self.assertError(self.check(block(**ok(color=bad))), "is not #rrggbb")

    def test_duplicate_name(self):
        self.assertError(self.check(block(**ok()), block(**ok())), "declared twice")

    def test_declared_and_replaced(self):
        self.assertError(
            self.check(block(**ok("a")), block(**ok("b", replaces=["a"]))),
            "both declared and in replaces",
        )

    def test_scope_color_mismatch(self):
        self.assertError(
            self.check(
                block(**ok("s::x", color="#111111")),
                block(**ok("s::y", color="#222222")),
            ),
            "does not match scope",
        )

    def test_scope_color_case_insensitive(self):
        code, msgs = self.check(
            block(**ok("s::x", color="#aabbcc")),
            block(**ok("s::y", color="#AABBCC")),
        )
        self.assertEqual(code, 0, msgs)

    def test_superseded_by_undeclared(self):
        self.assertError(
            self.check(block(**ok("a", superseded_by="ghost"))),
            "is not declared",
        )

    def test_description_over_githubs_limit(self):
        self.assertError(self.check(block(**ok(description="x" * 101))), "GitHub takes 100")

    def test_missing_file(self):
        self.assertError(labels.check_labels(HERE / "nope.toml"), "file not found")

    def raw(self, body, fragment):
        self.assertError(self.check(body), fragment)

    def test_wrong_field_types(self):
        good = 'name = "a"\ncolor = "#112233"\ndescription = "d"\n'
        cases = [
            ("name = 1\ncolor = \"#112233\"\ndescription = \"d\"\n", "label #1: 'name' must be a string"),
            (good.replace('color = "#112233"', "color = 5"), "a: 'color' must be a string"),
            (good.replace('description = "d"', "description = true"), "a: 'description' must be a string"),
            (good + "replaces = \"old\"\n", "a: 'replaces' must be a list of strings"),
            (good + "replaces = [1]\n", "a: 'replaces' must be a list of strings"),
            (good + "superseded_by = 3\n", "a: 'superseded_by' must be a string"),
        ]
        for body, fragment in cases:
            with self.subTest(fragment=fragment):
                self.raw("[[label]]\n" + body, fragment)

    def test_label_must_be_array_of_tables(self):
        self.raw('[label]\nname = "a"\n', "'label' must be an array of tables")
        self.raw('label = "a"\n', "'label' must be an array of tables")
        self.raw("label = [1]\n", "is not a table")


def decl(name, color="#112233", description="d", **extra):
    out = {"name": name, "color": color, "description": description}
    out.update(extra)
    return out


def remote(name, id=1, color="#112233", description="d"):
    return {
        "id": id,
        "name": name,
        "color": color,
        "description": description,
    }


class PlanTests(unittest.TestCase):
    def test_create(self):
        plan = labels.compute_plan([decl("a")], [], False)
        self.assertEqual([(a["action"], a["name"]) for a in plan], [("create", "a")])

    def test_color_case_only_is_no_update(self):
        plan = labels.compute_plan(
            [decl("a", color="#AABBCC")], [remote("a", color="#aabbcc")], False
        )
        self.assertEqual(plan, [])

    def test_color_change_updates(self):
        plan = labels.compute_plan(
            [decl("a", color="#111111")], [remote("a", color="#222222")], False
        )
        self.assertEqual(plan[0]["action"], "update")
        self.assertTrue(plan[0]["color_changed"])
        self.assertFalse(plan[0]["desc_changed"])

    def test_description_change_updates(self):
        plan = labels.compute_plan(
            [decl("a", description="new")], [remote("a", description="old")], False
        )
        self.assertEqual(plan[0]["action"], "update")
        self.assertTrue(plan[0]["desc_changed"])
        self.assertFalse(plan[0]["color_changed"])

    def test_rename_via_replaces(self):
        plan = labels.compute_plan(
            [decl("new", replaces=["old"])], [remote("old", id=7)], True
        )
        self.assertEqual(len(plan), 1, plan)
        self.assertEqual(plan[0]["action"], "rename")
        self.assertEqual(plan[0]["old_name"], "old")
        self.assertEqual(plan[0]["new_name"], "new")

    def test_extra_without_prune(self):
        plan = labels.compute_plan([], [remote("z", id=3)], False)
        self.assertEqual([(a["action"], a["name"]) for a in plan], [("extra", "z")])

    def test_delete_with_prune(self):
        plan = labels.compute_plan([], [remote("z", id=3)], True)
        self.assertEqual(
            [(a["action"], a["name"]) for a in plan],
            [("delete", "z")],
        )


class FetchTests(unittest.TestCase):
    def test_a_label_reads_as_it_is_declared(self):
        with mock.patch.object(labels, "github_request", return_value=[{"name": "a", "color": "aabbcc", "description": None}]):
            got = labels.fetch_remote_labels("o/r", "tok")
        self.assertEqual(got, [{"name": "a", "color": "#aabbcc", "description": ""}])

    def test_a_full_page_asks_for_the_next(self):
        pages = [[{"n": i} for i in range(100)], [{"n": 100}]]
        with mock.patch.object(labels, "github_request", side_effect=pages) as req:
            self.assertEqual(len(labels.fetch_all("x?state=open", "tok")), 101)
        self.assertEqual(req.call_args_list[1].args[0], "x?state=open&per_page=100&page=2")

    def test_a_pull_request_is_no_issue(self):
        data = [{"number": 1, "title": "a", "labels": []}, {"number": 2, "title": "b", "labels": [], "pull_request": {}}]
        with mock.patch.object(labels, "github_request", return_value=data):
            self.assertEqual([i["number"] for i in labels.fetch_open_issues("o/r", "tok")], [1])


class ApplyTests(unittest.TestCase):
    def test_each_action_is_the_call_github_takes(self):
        actions = [
            {"action": "rename", "old_name": "good old", "new_name": "a", "color": "#112233", "description": "d"},
            {"action": "create", "name": "b", "color": "#112233", "description": "d"},
            {"action": "delete", "name": "type::x"},
            {"action": "extra", "name": "y"},
        ]
        args = mock.Mock(repo="o/r", file=None, prune=True)
        with mock.patch.dict(labels.os.environ, {"GITHUB_TOKEN": "t"}), \
             mock.patch.object(labels, "fetch_remote_labels", return_value=[]), \
             mock.patch.object(labels, "compute_plan", return_value=actions), \
             mock.patch.object(labels, "print_plan"), \
             mock.patch.object(labels, "github_request") as req:
            labels.cmd_apply(args)
        self.assertEqual([c.args for c in req.call_args_list], [
            ("repos/o/r/labels/good%20old", "t", "PATCH", {"color": "112233", "description": "d", "new_name": "a"}),
            ("repos/o/r/labels", "t", "POST", {"name": "b", "color": "112233", "description": "d"}),
            ("repos/o/r/labels/type%3A%3Ax", "t", "DELETE", None),
        ])


class AreaTests(unittest.TestCase):
    declared = [
        {"name": "area::apps", "paths": ["apps/"]},
        {"name": "area::rareicon", "paths": ["apps/rareicon/"]},
        {"name": "area::agents", "paths": ["AGENTS.md"]},
    ]

    def test_the_longest_path_wins(self):
        self.assertEqual(labels.areas_for(["apps/rareicon/a.rs"], self.declared), ["area::rareicon"])

    def test_each_file_adds_its_own(self):
        self.assertEqual(labels.areas_for(["apps/x/a", "AGENTS.md", "README.md"], self.declared), ["area::agents", "area::apps"])

    def test_a_file_path_matches_whole(self):
        self.assertEqual(labels.areas_for(["AGENTS.md.bak"], self.declared), [])


class ConfigTests(unittest.TestCase):
    def test_every_form_and_bot_is_read(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            root = Path(tmp)
            (root / ".github/ISSUE_TEMPLATE").mkdir(parents=True)
            (root / ".github/ISSUE_TEMPLATE/a.md").write_text('---\nlabels: ["0", "type::bug"]\n---\n')
            (root / ".github/ISSUE_TEMPLATE/b.md").write_text("---\nlabels: 1, x\n---\n")
            (root / ".github/dependabot.yml").write_text("      labels:\n          - y\n          - 'z'\n      ignore:\n          - dependency-name: q\n")
            (root / "renovate.json").write_text('{"labels": ["r"], "packageRules": [{"addLabels": ["s"]}], "vulnerabilityAlerts": {"labels": ["t"]}}')
            self.assertEqual([l for _, l in labels.config_labels(root)], ["0", "type::bug", "1", "x", "y", "z", "r", "t", "s"])


class UsesTests(unittest.TestCase):
    def scan(self, files):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            root = Path(tmp)
            for rel, text in files.items():
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(text)
            return labels.find_label_uses(root, [Path(p) for p in files], {"type", "status", "area"})

    def test_finds_quoted_and_joined_labels(self):
        uses = self.scan({"src/a.rs": 'const L: &str = "type::bug,area::apps";\nlet x = "status::approved";\n'})
        self.assertEqual([u[2] for u in uses], ["type::bug", "area::apps", "status::approved"])

    def test_skips_code_paths_casts_and_tests(self):
        uses = self.scan({
            "src/b.rs": "use status::Code;\nlet t = status::from(1);\nq = \"SELECT status::text\";\n",
            "src/tests/c.py": 'x = "type::nope"\n',
            "src/d.test.ts": 'const y = "type::nope";\n',
        })
        self.assertEqual(uses, [])

    def test_undeclared_and_superseded_are_errors(self):
        declared = [decl("type::bug"), decl("type::performance", superseded_by="type::perf"), decl("type::perf")]
        uses = [(Path("a.rs"), 1, "type::bug"), (Path("a.rs"), 2, "type::performance"), (Path("a.rs"), 3, "type::nope")]
        errors = labels.check_uses(declared, uses)
        self.assertEqual(len(errors), 2)
        self.assertIn("superseded by type::perf", errors[0])
        self.assertIn("not declared", errors[1])


class IssueTests(unittest.TestCase):
    declared = [
        {"name": "area::apps", "color": "#0052cc", "description": "d"},
        {"name": "area::rentearth", "color": "#0052cc", "description": "d", "titles": ["rentearth"]},
    ]

    def problems(self, *issues):
        return labels.issue_problems(list(issues), self.declared)

    def test_a_labelled_issue_passes(self):
        self.assertEqual(self.problems({"number": 1, "title": "rentearth: x", "labels": ["area::rentearth"]}), [])

    def test_an_issue_without_area_is_named(self):
        (p,) = self.problems({"number": 2, "title": "docs: y", "labels": ["type::docs"]})
        self.assertIn("#2", p)
        self.assertIn("no area:: label", p)

    def test_a_game_title_needs_its_label(self):
        (p,) = self.problems({"number": 3, "title": "RentEarth: clouds", "labels": ["area::apps"]})
        self.assertIn("lacks area::rentearth", p)

    def test_a_word_inside_another_does_not_match(self):
        self.assertEqual(self.problems({"number": 4, "title": "unrentearthly", "labels": ["area::apps"]}), [])

    def test_titles_must_be_strings(self):
        with tempfile.TemporaryDirectory(dir=HERE) as tmp:
            path = Path(tmp) / "labels.toml"
            path.write_text('[[label]]\nname = "a"\ncolor = "#112233"\ndescription = "d"\ntitles = [1]\n')
            code, msgs = labels.check_labels(path)
        self.assertEqual(code, 1)
        self.assertTrue(any("'titles'" in m for m in msgs), msgs)


if __name__ == "__main__":
    unittest.main()
