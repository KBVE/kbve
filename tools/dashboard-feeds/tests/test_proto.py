import json
import sys
import unittest
import unittest.mock
from pathlib import Path

from google.protobuf import descriptor_pb2, descriptor_pool, json_format, message_factory

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import feeds  # noqa: E402

DESCRIPTOR = feeds.ROOT / "crates/kbve-proto/src/descriptor.binpb"


def message(name):
    files = descriptor_pb2.FileDescriptorSet.FromString(DESCRIPTOR.read_bytes())
    pool = descriptor_pool.DescriptorPool()
    for f in files.file:
        pool.Add(f)
    return message_factory.GetMessageClass(pool.FindMessageTypeByName(f"kbve.feeds.v1.{name}"))


class Proto3Json(unittest.TestCase):
    """json_format refuses a field the proto does not have and a value of another type."""

    def read(self, name, feed):
        return json_format.ParseDict(json.loads(json.dumps(feed)), message(name)())

    def built_security(self):
        npm = {
            "advisories": {
                "1": {
                    "id": 1, "title": "t", "severity": "moderate", "module_name": "m", "url": None,
                    "patched_versions": ">=2", "findings": [{"version": "1.0.0"}],
                }
            },
            "metadata": {"totalDependencies": 1},
        }
        cargo = {
            "lockfile": {"dependency-count": 2},
            "vulnerabilities": {
                "list": [{"advisory": {"id": "RUSTSEC-1", "title": "t"}, "package": {"name": "h2", "version": "0.3.0"}}]
            },
            "warnings": {"yanked": [{"package": {"name": "x", "version": "1.0.0"}}]},
        }
        with unittest.mock.patch.object(feeds, "need"), unittest.mock.patch.object(
            feeds, "run", lambda cmd, **_: json.dumps(npm if cmd[0] == "pnpm" else cargo)
        ):
            return feeds.build_security()

    def test_security(self):
        out = self.built_security()
        msg = self.read("SecurityFeed", out)
        self.assertEqual(msg.generated_at.ToJsonString(), out["generated_at"])
        self.assertEqual((msg.summary.critical, msg.summary.medium, msg.summary.info), (0, 2, 1))
        self.assertTrue(msg.summary.HasField("critical"))
        self.assertEqual(msg.ecosystems["cargo"].advisories[1].kind, "yanked")

    def test_an_accepted_advisory_is_counted_and_not_named(self):
        out = self.built_security()
        self.assertTrue(all(isinstance(e["accepted"], int) for e in out["ecosystems"].values()))
        for source in (".cargo/audit.toml", "pnpm-workspace.yaml"):
            for m in feeds.IGNORE_ENTRY.finditer(feeds.ignore_text(feeds.ROOT / source)):
                self.assertNotIn(m[1], json.dumps(out))

    def test_releases(self):
        entries = [
            {"project": "a", "lanes": ["docker"], "manifest": "1.0.1", "released": "1.0.0", "commits_since": 3},
            {"project": "b", "lanes": ["crates", "npm"], "manifest": None, "released": None, "commits_since": None},
        ]
        out = {"generated_at": feeds.now_utc(), **feeds.summarize_releases(feeds.build_rows(entries))}
        msg = self.read("ReleasesFeed", out)
        self.assertEqual((msg.total, msg.waiting, msg.summary["tag-pending"], msg.summary["current"]), (2, 1, 1, 0))
        self.assertEqual(msg.rows[0].commits_since, 3)
        self.assertFalse(msg.rows[1].HasField("released"))

    def test_the_published_files(self):
        for name, file in (("SecurityFeed", "security"), ("ReleasesFeed", "releases")):
            self.read(name, json.loads((feeds.OUT / f"{file}.json").read_text()))


if __name__ == "__main__":
    unittest.main()
