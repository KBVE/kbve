import unittest

from pg_extensions import SETTING, problems


def cluster(parameters, preload=("supautils",)):
    return {
        "apiVersion": "postgresql.cnpg.io/v1",
        "kind": "Cluster",
        "metadata": {"name": "c"},
        "spec": {"postgresql": {"parameters": parameters, "shared_preload_libraries": list(preload)}},
    }


class PgExtensions(unittest.TestCase):
    def test_a_stated_empty_list_passes(self):
        self.assertEqual(problems([cluster({SETTING: ""})]), (1, []))

    def test_one_name_fails(self):
        self.assertEqual(len(problems([cluster({SETTING: "pg_trgm"})])[1]), 1)

    def test_a_dropped_or_null_setting_fails(self):
        self.assertEqual(len(problems([cluster({}), cluster({SETTING: None})])[1]), 2)

    def test_a_cluster_without_supautils_is_not_counted(self):
        self.assertEqual(problems([cluster({}, preload=("pg_cron",)), None]), (0, []))


if __name__ == "__main__":
    unittest.main()
