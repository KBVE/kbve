import unittest

from lfs_gc import problems


def app(section, env=(), chart="forgejo"):
    config = {} if section is None else {"cron.gc_lfs": section}
    values = {"gitea": {"config": config, "additionalConfigFromEnvs": list(env)}}
    return {"spec": {"sources": [{"chart": chart, "helm": {"valuesObject": values}}]}}


class LfsGc(unittest.TestCase):
    def test_stated_off_passes(self):
        self.assertEqual(problems(app({"ENABLED": False})), [])

    def test_turned_on_fails(self):
        self.assertEqual(len(problems(app({"ENABLED": True}))), 1)

    def test_a_quoted_value_fails(self):
        self.assertEqual(len(problems(app({"ENABLED": "true"}))), 1)

    def test_a_dropped_section_fails(self):
        self.assertEqual(len(problems(app(None))), 1)

    def test_an_env_override_fails(self):
        env = [{"name": "FORGEJO__CRON_0X2E_GC_LFS__ENABLED", "value": "true"}]
        self.assertEqual(len(problems(app({"ENABLED": False}, env))), 1)

    def test_a_moved_chart_fails_rather_than_passing_unread(self):
        self.assertEqual(len(problems(app({"ENABLED": False}, chart="other"))), 1)


if __name__ == "__main__":
    unittest.main()
