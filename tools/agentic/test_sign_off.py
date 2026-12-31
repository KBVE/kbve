import contextlib
import io
import os
import shutil
import tempfile
import types
import unittest
from pathlib import Path
from unittest import mock

import harness
import sign_off

OWNER, REVIEWER, WORKER = 1, 7, 3
PROTO = 'syntax = "proto3";\nmessage X { string a = 1; }\n'
BRANCH = "trunk/agy-x-1700000000"


class Repo(unittest.TestCase):
    """A clone whose origin serves pull request 7, as GitHub would: dev, and the head's own branch."""

    @classmethod
    def setUpClass(cls):
        clean = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        for who in ("AUTHOR", "COMMITTER"):
            clean |= {f"GIT_{who}_NAME": "t", f"GIT_{who}_EMAIL": "t@example.invalid"}
        clean |= {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
        env = mock.patch.dict(os.environ, clean, clear=True)
        env.start()
        cls.addClassCleanup(env.stop)
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.made = Path(tmp.name, "made")
        cls.origin = cls.made / "origin"
        harness.git("init", "-q", "--template=", "-b", "dev", str(cls.origin))
        cls.base = cls.commit(cls, {"schemas/x.proto": PROTO, "a.txt": "1\n"})
        harness.git("clone", "-q", "origin", "top", cwd=cls.made)
        harness.git("remote", "set-url", "origin", "../origin", cwd=cls.made / "top")
        # From here on origin has the pull request's branch checked out, and dev stays at the base.
        harness.git("checkout", "-q", "-b", BRANCH, cwd=cls.origin)
        cls.first = cls.commit(cls, {"schemas/x.proto": PROTO + "message Added {}\n"})

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        copy = shutil.copytree(self.made, Path(tmp.name, "copy"))
        self.origin, self.top = copy / "origin", copy / "top"
        self.head = self.first
        self.labels, self.notes = ["hold::owner"], []
        root = mock.patch.object(harness, "root", return_value=self.top)
        root.start()
        self.addCleanup(root.stop)

    def commit(self, files):
        for name, text in files.items():
            path = self.origin / name
            path.parent.mkdir(parents=True, exist_ok=True)
            if text is None:
                path.unlink()
            else:
                path.write_text(text)
        harness.git("add", ".", cwd=self.origin)
        harness.git("commit", "-q", "--allow-empty", "-m", "x", cwd=self.origin)
        self.head = harness.git("rev-parse", "HEAD", cwd=self.origin)
        harness.git("update-ref", "refs/pull/7/head", self.head, cwd=self.origin)
        return self.head

    def pull(self):
        return {
            "number": 7,
            "state": "open",
            "merged": False,
            "draft": False,
            "title": "feat: x",
            "html_url": "u",
            "labels": [{"name": name} for name in self.labels],
            "head": {"ref": BRANCH, "sha": self.head},
            "base": {"ref": "dev"},
            "user": {"id": WORKER},
            "mergeable_state": "clean",
            "changed_files": 0,
            "node_id": "PR_x",
        }

    def check_runs(self):
        return {"check_runs": [{"status": "completed", "conclusion": "success"}]}

    def sign(self, answer="7", account=OWNER, while_asked=None):
        def github(method, path, token, body=None, **params):
            if method == "DELETE":
                self.assertEqual(path, "issues/7/labels/hold%3A%3Aowner")
                self.labels.remove("hold::owner")
                return []
            if method == "POST":
                self.notes.append({"user": {"id": account}, "body": body})
                return {}
            if path.endswith("/comments"):
                return list(self.notes)
            if path.startswith("commits/"):
                return self.check_runs()
            return self.pull()

        def ask(_):
            if while_asked:
                while_asked()
            return answer

        self.out = io.StringIO()
        with (
            mock.patch.object(sign_off, "owner_token", return_value="t"),
            mock.patch.object(
                harness, "github_request", side_effect=lambda *a, **kw: (github(*a, **kw), {})
            ),
            contextlib.redirect_stdout(self.out),
        ):
            return sign_off.sign_off("7", ask=ask)


class SignOff(Repo):
    def test_a_session_that_says_so_is_refused(self):
        self.assertIsNone(sign_off.refusal({}, True))
        for env, tty in (
            ({"CLAUDECODE": "1"}, True),
            ({"KBVE_AGENT_ROLE": "reviewer"}, True),
            ({}, False),
        ):
            self.assertIn("only the owner", sign_off.refusal(env, tty))

    def test_the_number_typed_signs_it_off(self):
        self.assertTrue(self.sign())
        self.assertEqual(self.labels, [])
        body = self.notes[-1]["body"]
        self.assertIn("`schemas/x.proto`", body)
        self.assertIn("does not prove", body)
        self.assertIn("GitHub account", body)
        self.assertNotIn("The owner signed", body)
        self.assertEqual(harness.sign_offs(self.notes)[0][:2], (OWNER, self.head))

    def test_the_diff_is_shown_before_the_question(self):
        seen = []
        self.commit({"a.txt": "2\n"})
        self.sign(while_asked=lambda: seen.append(self.out.getvalue()))
        self.assertIn("+message Added {}", seen[0])
        self.assertIn("a.txt", seen[0])

    def test_a_proto_marked_binary_is_still_shown(self):
        self.commit({".gitattributes": "*.proto binary\n"})
        (self.top / ".gitattributes").write_text("*.proto binary\n")
        self.sign("")
        self.assertIn("+message Added {}", self.out.getvalue())

    def test_anything_else_leaves_it(self):
        for answer in ("", "y", "8"):
            self.assertFalse(self.sign(answer))
        self.assertEqual((self.labels, self.notes), (["hold::owner"], []))

    def test_what_changed_meanwhile_is_not_signed(self):
        self.assertFalse(self.sign(while_asked=lambda: self.commit({"a.txt": "2\n"})))
        self.assertEqual((self.labels, self.notes), (["hold::owner"], []))

    def test_what_was_never_held_is_not_signed(self):
        self.labels = []
        self.assertFalse(self.sign())
        self.assertEqual(self.notes, [])

    def test_a_later_head_can_be_signed_before_the_label_is_back(self):
        self.sign()
        self.commit({"a.txt": "2\n"})
        self.assertTrue(self.sign())
        self.assertNotIn("taken off", self.notes[-1]["body"])

    def test_a_proto_renamed_to_another_ending_is_listed(self):
        self.commit({"schemas/x.proto": None, "schemas/x.txt": PROTO})
        changes = harness.proto_changes(self.base, self.head, self.origin)
        self.assertEqual([(c[0], c[2]) for c in changes], [("schemas/x.proto", "0" * 40)])

    def test_a_path_or_title_is_only_text(self):
        self.assertEqual(sign_off.plain("a\x1b[2J\u202e\r\tb\n"), "a\\x1b[2J\\u202e\\r\tb\n")
        marker = harness.sign_off_marker("c" * 40, "d" * 64)
        path = f"a`\n/unlabel ~x\n\n{marker}\n\n.proto"
        body = sign_off.note(self.head, [(path, "0" * 40, "1" * 40)], True)
        self.assertFalse([l for l in body.split("\n") if l.startswith("/")])
        self.assertEqual(body.count("<!--"), 1)
        self.assertEqual(harness.sign_offs([{"body": body}])[0][1], self.head)


class Gate(Repo):
    def merge(self, dry_run=False):
        """Whether the gate let it through, and why not."""
        merged = []
        review = {
            "user": {"id": REVIEWER},
            "body": harness.review_marker("claude", self.head, 0),
        }

        def github(method, path, token, body=None, **params):
            if method == "POST" and path.endswith("/comments"):
                self.notes.append({"user": {"id": REVIEWER}, "body": body})
            elif method == "POST" and path.endswith("/labels"):
                self.labels.extend(params["labels"])
            elif path.endswith("/merge"):
                merged.append(params["sha"])
            elif path == "/user":
                return {"id": REVIEWER}
            elif path == "collaborators":
                return [
                    {"id": OWNER, "permissions": {"admin": True}},
                    {"id": WORKER, "permissions": {"admin": False, "push": True}},
                ]
            elif path.endswith("/comments"):
                return [review, *self.notes]
            elif path.endswith("/files"):
                return []
            elif path.startswith("commits/"):
                return self.check_runs()
            else:
                return self.pull()
            return {}

        err = io.StringIO()
        with (
            mock.patch.object(harness, "reviewer_token", return_value="t"),
            mock.patch.object(harness, "states", return_value=[]),
            mock.patch.object(
                harness,
                "github_request",
                side_effect=lambda *a, **kw: (github(*a, **kw), {}),
            ),
            contextlib.redirect_stdout(io.StringIO()),
            contextlib.redirect_stderr(err),
        ):
            code = harness.merge(None, types.SimpleNamespace(number=7, dry_run=dry_run))
        self.assertEqual(bool(merged), code == 0 and not dry_run)
        return code == 0, err.getvalue()

    def test_the_signed_head_merges(self):
        self.assertFalse(self.merge()[0])
        self.sign()
        self.assertEqual(self.merge(), (True, ""))

    def test_a_later_head_is_held_again(self):
        for files in (
            {"schemas/x.proto": PROTO + "message Other {}\n"},
            {"schemas/new.proto": PROTO},
            {"schemas/x.proto": None},
            {"a.txt": "2\n"},
        ):
            with self.subTest(files=files):
                self.labels = ["hold::owner"]
                self.commit({"schemas/x.proto": PROTO + "message Added {}\n"})
                self.sign()
                self.commit({**files, "n": self.head})
                ok, why = self.merge(dry_run=True)
                self.assertFalse(ok)
                self.assertIn("signs it off again", why)
                self.assertEqual(self.labels, [])
                self.assertFalse(self.merge()[0])
                self.assertEqual(self.labels, ["hold::owner"])
                self.sign()
                self.assertTrue(self.merge()[0])

    def held_again(self):
        return [n["body"] for n in self.notes if "kbve-held-again" in n["body"]]

    def test_a_hold_put_back_says_why_once_per_head(self):
        self.sign()
        signed = self.head
        for count in (1, 2):
            self.commit({"a.txt": f"{count + 1}\n"})
            self.labels = []
            self.merge(dry_run=True)
            self.assertEqual(len(self.held_again()), count - 1)
            for _ in range(2):
                self.labels = []
                ok, why = self.merge()
                self.assertFalse(ok)
                self.assertIn("hold::owner is back", why)
                self.assertEqual(self.labels, ["hold::owner"])
                self.assertEqual(len(self.held_again()), count)
            for text in (signed, self.head, "moon run agentic:sign-off -- 7"):
                self.assertIn(text, self.held_again()[-1])

    def test_a_hold_still_there_is_not_announced(self):
        self.sign()
        self.commit({"a.txt": "2\n"})
        self.labels = ["hold::owner"]
        self.assertNotIn("is back", self.merge()[1])
        self.assertEqual(self.held_again(), [])

    def test_another_accounts_note_does_not_silence_it(self):
        self.sign()
        self.commit({"a.txt": "2\n"})
        marker = f"<!-- kbve-held-again sha={self.head} -->"
        self.notes.append({"user": {"id": WORKER}, "body": marker})
        self.merge()
        self.assertEqual(len(self.held_again()), 2)

    def test_the_same_head_over_another_base_is_held_again(self):
        # Two commits on dev's base: the owner saw both. Once the first lands, the
        # same head differs from dev by the second alone, and that is not what was shown.
        self.commit({"schemas/x.proto": PROTO + "message Added {}\nmessage Second {}\n"})
        self.sign()
        self.assertEqual(self.merge(), (True, ""))
        harness.git("update-ref", "refs/heads/dev", self.first, cwd=self.origin)
        self.assertIn("signs it off again", self.merge()[1])

    def test_a_yes_from_another_account_does_not_count(self):
        self.sign(account=WORKER)
        self.assertIn("signs it off again", self.merge()[1])

    def test_what_was_never_signed_needs_no_yes(self):
        self.labels = []
        self.assertTrue(self.merge()[0])
        self.commit({"a.txt": "2\n"})
        self.assertTrue(self.merge()[0])


if __name__ == "__main__":
    unittest.main()
