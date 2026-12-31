"""Gives every KBVE staff member a Forgejo account, and takes it back.

An account belongs to a person by KBVE user id (its login_name), never by name:
two people can hold one name on the two sides.
"""
import base64
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

ORG = "KBVE"
TEAM = "Staff"
MAIL = "herbmail.com"
# What Forgejo accepts of the names kbve.com allows.
NAME = re.compile(r"(?=.{1,40}$)[a-z0-9]+([_-][a-z0-9]+)*")


def plan(roster, users, members, source_id, links, hold):
    """Returns the steps as (action, forgejo name, KBVE row or None), and notes to log."""
    if not roster:
        raise ValueError("the staff roster is empty; refusing to remove everyone")
    steps, notes = [], []
    by_id = {u["login_name"]: u for u in users if u["source_id"] == source_id and u["login_name"]}
    by_name = {u["login"].lower(): u for u in users}
    keep = set()
    for row in roster:
        name = row["username"]
        user = by_id.get(row["user_id"])
        if name in hold:
            notes.append(f"{name}: held in config.json")
            if user:
                keep.add(user["login"].lower())
            continue
        if user is None and name in links:
            user = by_name.get(links[name].lower())
            if user is None:
                notes.append(f"{name}: links to {links[name]}, which does not exist")
                continue
            if user["is_admin"] or user["login_name"]:
                notes.append(f"{name}: {user['login']} is an admin or someone else's; not linked")
                continue
            steps.append(("link", user["login"], row))
        elif user is None and name.lower() in by_name:
            notes.append(f"{name}: a Forgejo account has this name and no KBVE id; left alone")
            continue
        elif user is None and not NAME.fullmatch(name):
            notes.append(f"{name}: Forgejo does not take this name")
            continue
        elif user is None:
            steps.append(("create", name, row))
            steps.append(("join", name, row))
            keep.add(name.lower())
            continue
        login = user["login"]
        keep.add(login.lower())
        if login.lower() not in members:
            # Still in the team, a block is an admin's and stands.
            if user["prohibit_login"] and made_here(user):
                steps.append(("unblock", login, row))
            steps.append(("join", login, row))
    for login in sorted(members - keep):
        user = by_name.get(login)
        if user is None or user["is_admin"]:
            continue
        steps.append(("leave", user["login"], None))
        if user["login_name"] in by_id and made_here(user) and not user["prohibit_login"]:
            steps.append(("block", user["login"], None))
    return steps, notes


def made_here(user):
    return user["email"].lower() == f"{user['login']}@{MAIL}".lower()


class Forgejo:
    def __init__(self, url, user, password):
        self.url = url.rstrip("/") + "/api/v1"
        self.auth = "Basic " + base64.b64encode(f"{user}:{password}".encode()).decode()

    def call(self, method, path, body=None):
        req = urllib.request.Request(
            self.url + path,
            method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": self.auth, "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(req, timeout=30) as res:
                raw = res.read()
        except urllib.error.HTTPError as err:
            raise RuntimeError(f"{method} {path}: {err.code} {err.read()[:300]!r}") from None
        return json.loads(raw) if raw else None

    def pages(self, path):
        out, page = [], 1
        while True:
            got = self.call("GET", f"{path}?limit=50&page={page}")
            if not got:
                return out
            out += got
            page += 1

    def team(self, repos):
        found = [t for t in self.pages(f"/orgs/{ORG}/teams") if t["name"] == TEAM]
        team = found[0] if found else self.call("POST", f"/orgs/{ORG}/teams", {
            "name": TEAM,
            "description": "KBVE staff, kept by the staff-sync job",
            "permission": "write",
            "units_map": {"repo.code": "write"},
            "includes_all_repositories": False,
            "can_create_org_repo": False,
        })
        has = {r["name"] for r in self.pages(f"/teams/{team['id']}/repos")}
        for repo in repos:
            if repo not in has:
                self.call("PUT", f"/teams/{team['id']}/repos/{ORG}/{repo}")
                print(f"team {TEAM}: write on {ORG}/{repo}")
        for repo in sorted(has - set(repos)):
            self.call("DELETE", f"/teams/{team['id']}/repos/{ORG}/{repo}")
            print(f"team {TEAM}: no longer on {ORG}/{repo}")
        return team["id"]

    def apply(self, step, team, source_id):
        action, login, row = step
        at = "/" + urllib.parse.quote(login, safe="")
        if action == "create":
            self.call("POST", "/admin/users", {
                "username": login,
                "email": f"{login}@{MAIL}",
                "source_id": source_id,
                "login_name": row["user_id"],
                "must_change_password": False,
                "restricted": True,
                "send_notify": False,
            })
        elif action == "link":
            self.edit(login, source_id, row["user_id"])
        elif action in ("block", "unblock"):
            user = self.call("GET", "/users" + at)
            self.edit(login, source_id, user["login_name"], prohibit_login=action == "block")
        elif action == "join":
            self.call("PUT", f"/teams/{team}/members{at}")
        elif action == "leave":
            self.call("DELETE", f"/teams/{team}/members{at}")

    def edit(self, login, source_id, login_name, **fields):
        body = {"source_id": source_id, "login_name": login_name, **fields}
        self.call("PATCH", "/admin/users/" + urllib.parse.quote(login, safe=""), body)


def main():
    with open(os.environ["ROSTER"]) as f:
        roster = json.load(f)
    with open(os.environ["CONFIG"]) as f:
        config = json.load(f)
    source_id = config["source_id"]
    api = Forgejo(os.environ["FORGEJO_URL"], os.environ["FORGEJO_USER"], os.environ["FORGEJO_PASSWORD"])
    team = api.team(config["repos"])
    members = {u["login"].lower() for u in api.pages(f"/teams/{team}/members")}
    users = api.pages("/admin/users")
    steps, notes = plan(roster, users, members, source_id, config["links"], config["hold"])
    for note in notes:
        print(f"skip {note}")
    failed = set()
    for step in steps:
        if step[1] in failed:
            continue
        try:
            api.apply(step, team, source_id)
            print(f"{step[0]} {step[1]}")
        except RuntimeError as err:
            failed.add(step[1])
            print(f"FAILED {step[0]} {step[1]}: {err}", file=sys.stderr)
    print(f"{len(roster)} staff, {len(steps)} steps, {len(failed)} failed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
