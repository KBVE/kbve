import json
import tempfile
import unittest
from pathlib import Path

from check import check

ENGLISH = {
    "hello": "Hello {{name}}",
    "menu": {"quit": "Quit"},
    "match_one": "{{count}} match",
    "match_other": "{{count}} matches",
}


class CheckTest(unittest.TestCase):
    def run_check(self, spanish, english=ENGLISH, codes=("en", "es"), name="a.json"):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "locales.json").write_text(json.dumps([{"code": c, "name": c} for c in codes]))
            for code, file, data in (("en", "a.json", english), ("es", name, spanish)):
                (root / code).mkdir()
                text = data if isinstance(data, str) else json.dumps(data)
                (root / code / file).write_text(text)
            return check(root)

    def assert_one_error(self, text, *args, **kwargs):
        errors, _ = self.run_check(*args, **kwargs)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn(text, errors[0])

    def test_a_missing_key_is_counted_and_passes(self):
        errors, coverage = self.run_check({"hello": "Hola {{name}}"})
        self.assertEqual(errors, [])
        self.assertEqual(coverage, ["es/a.json: 3 of 4 keys fall back to English"])

    def test_a_key_english_lacks(self):
        self.assert_one_error("menu.exit is not in English", {"menu": {"exit": "Salir"}})

    def test_a_group_where_english_has_a_string(self):
        self.assert_one_error("hello.x is not in English", {"hello": {"x": "Hola"}})

    def test_a_renamed_slot(self):
        self.assert_one_error("hello has slots", {"hello": "Hola {{nombre}}"})

    def test_a_slot_in_the_wrong_braces(self):
        self.assert_one_error("hello has slots", {"hello": "Hola {name}"})

    def test_a_dropped_slot(self):
        self.assert_one_error("hello has slots", {"hello": "Hola"})

    def test_a_plural_form_english_does_not_use(self):
        errors, _ = self.run_check({"match_many": "{{count}} de partidas", "match_one": "una"})
        self.assertEqual(errors, [])

    def test_a_plural_form_of_no_family(self):
        self.assert_one_error("goal_many is not in English", {"goal_many": "{{count}}"})

    def test_an_english_family_without_other(self):
        self.assert_one_error("has no _other", {}, english={"goal_one": "a goal"})

    def test_an_empty_string(self):
        self.assert_one_error("not a non-empty string", {"hello": ""})

    def test_a_duplicate_key(self):
        self.assert_one_error("duplicate key", '{"hello": "a", "hello": "b"}')

    def test_broken_json(self):
        self.assert_one_error("es/a.json", '{"hello": ')

    def test_a_broken_english_catalog_is_reported_once(self):
        self.assert_one_error("en/a.json", {"hello": "Hola"}, english="{")

    def test_a_catalog_english_lacks(self):
        self.assert_one_error("no such catalog", {"hello": "Hola"}, name="b.json")

    def test_a_directory_not_listed(self):
        self.assert_one_error("es/ is not in locales.json", {}, codes=("en",))

    def test_a_listed_code_without_a_directory(self):
        self.assert_one_error("fr has no directory", {}, codes=("en", "es", "fr"))


if __name__ == "__main__":
    unittest.main()
