import importlib.util
import unittest
from pathlib import Path

import kube_tree

PATH = Path(__file__).resolve().parents[2] / kube_tree.NAME / "forgejo/manifests/staff-sync/sync.py"
sync = None
if PATH.is_file():
    spec = importlib.util.spec_from_file_location("forgejo_staff_sync", PATH)
    sync = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(sync)


def user(login, uuid="", email="x@example.com", admin=False, blocked=False):
    return {"login": login, "login_name": uuid, "source_id": 1 if uuid else 0,
            "email": email, "is_admin": admin, "prohibit_login": blocked}


def made(login, uuid="", **kw):
    """An account the sync made: it gives its accounts this email."""
    return user(login, uuid, f"{login}@{sync.MAIL}", **kw)


def row(name, uuid):
    return {"username": name, "user_id": uuid}


def steps(roster, users, members=(), links=None, hold=()):
    got, _ = sync.plan(roster, users, set(members), 1, links or {}, hold)
    return [s[:2] for s in got]


@unittest.skipUnless(sync, f"{PATH.name} is in the kube tree, which this checkout lacks")
class StaffSync(unittest.TestCase):
    def test_new_staff_get_an_account_in_the_team(self):
        self.assertEqual(steps([row("alice", "u1")], []), [("create", "alice"), ("join", "alice")])

    def test_a_settled_member_needs_nothing(self):
        self.assertEqual(steps([row("alice", "u1")], [user("alice", "u1")], ["alice"]), [])

    def test_the_id_wins_over_the_name(self):
        users = [user("carol-old", "u1"), user("carol")]
        self.assertEqual(steps([row("carol", "u1")], users), [("join", "carol-old")])

    def test_a_taken_name_is_left_alone(self):
        self.assertEqual(steps([row("dave", "u1")], [user("Dave", admin=True)]), [])

    def test_a_link_ties_the_account_once(self):
        got = steps([row("erin", "u1")], [user("erin")], links={"erin": "erin"})
        self.assertEqual(got, [("link", "erin"), ("join", "erin")])

    def test_a_link_never_takes_an_admin_or_another_persons_account(self):
        for held in (user("erin", admin=True), user("erin", "u2")):
            self.assertEqual(steps([row("erin", "u1")], [held], links={"erin": "erin"}), [])

    def test_held_staff_get_nothing(self):
        self.assertEqual(steps([row("frank", "u1")], [], hold=["frank"]), [])

    def test_lost_staff_leave_and_only_a_made_account_is_blocked(self):
        users = [user("a", "u1"), made("alice", "u2"), user("old", "u3")]
        got = steps([row("a", "u1")], users, ["a", "alice", "old"])
        self.assertEqual(got, [("leave", "alice"), ("block", "alice"), ("leave", "old")])

    def test_returning_staff_are_let_back_in(self):
        users = [made("alice", "u1", blocked=True)]
        self.assertEqual(steps([row("alice", "u1")], users), [("unblock", "alice"), ("join", "alice")])

    def test_a_block_made_by_hand_stands(self):
        for email in ("x@example.com", f"alice@{sync.MAIL}"):
            users = [user("alice", "u1", email, blocked=True)]
            self.assertEqual(steps([row("alice", "u1")], users, ["alice"]), [])

    def test_an_account_not_tied_to_kbve_is_never_blocked(self):
        users = [user("a", "u1"), made("heidi")]
        self.assertEqual(steps([row("a", "u1")], users, ["a", "heidi"]), [("leave", "heidi")])

    def test_a_held_account_is_left_as_it_is(self):
        users = [made("alice", "u1", blocked=True)]
        for members in ([], ["alice"]):
            self.assertEqual(steps([row("alice", "u1")], users, members, hold=["alice"]), [])

    def test_a_name_forgejo_refuses_is_skipped(self):
        for name in ("_foo", "foo-", "a--b", "a_-b", "x" * 41):
            self.assertEqual(steps([row(name, "u1")], []), [])
        self.assertEqual(len(steps([row("a-b_c", "u1")], [])), 2)

    def test_an_empty_roster_removes_nobody(self):
        with self.assertRaises(ValueError):
            steps([], [user("alice", "u1")], ["alice"])


if __name__ == "__main__":
    unittest.main()
