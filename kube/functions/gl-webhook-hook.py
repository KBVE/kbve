#!/usr/bin/env python3
"""Create or update kbve/workspace's GitLab hook for gl-webhook.

The hook token is read from the cluster's gl-webhook-secret and the API token
from GITLAB_ENV in the repo's .env; neither is printed or written anywhere.

    python3 -I kube/functions/gl-webhook-hook.py [--dry-run]
    python3 -I kube/functions/gl-webhook-hook.py --backfill [--dry-run]

--backfill replays every open, non-confidential issue into gl-webhook as an
"open" Issue Hook, once, so each gets a thread.
"""

import base64
import json
import pathlib
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

API = "https://gitlab.com/api/v4"
USER_AGENT = "kbve-gl-webhook-hook/1"
PROJECT = "kbve/workspace"
GUILD = "342732838598082562"
URL = f"https://supabase.kbve.com/functions/v1/gl-webhook/{GUILD}"
EVENTS = {
    "issues_events": True,
    "note_events": True,
    "confidential_issues_events": False,
    "confidential_note_events": False,
    "push_events": False,
    "merge_requests_events": False,
    "tag_push_events": False,
    "pipeline_events": False,
    "job_events": False,
    "wiki_page_events": False,
    "releases_events": False,
    "enable_ssl_verification": True,
}


def env_value(key: str) -> str:
    root = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True, check=True
    ).stdout.strip()
    for line in (pathlib.Path(root) / ".env").read_text().splitlines():
        line = line.strip().removeprefix("export ").strip()
        if line.startswith(f"{key}="):
            value = line.split("=", 1)[1].strip()
            if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
                value = value[1:-1]
            if value:
                return value
    sys.exit(f"{key} not in .env")


def cluster_secret() -> str:
    out = subprocess.run(
        ["kubectl", "-n", "kilobase", "get", "secret", "gl-webhook-secret", "-o", "jsonpath={.data.token}"],
        capture_output=True, text=True, check=True,
    ).stdout
    if not out:
        sys.exit("gl-webhook-secret has no token yet (has Argo synced kube/functions?)")
    return base64.b64decode(out).decode()


def call(method: str, path: str, pat: str, body: dict | None = None):
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(f"{API}{path}", data=data, method=method)
    req.add_header("PRIVATE-TOKEN", pat)
    req.add_header("User-Agent", USER_AGENT)
    req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            return json.loads(resp.read() or b"null")
    except urllib.error.HTTPError as e:
        sys.exit(f"{method} {path}: HTTP {e.code}")


def open_issues(pat: str, pid: str) -> list[dict]:
    issues, page = [], 1
    while True:
        batch = call("GET", f"/projects/{pid}/issues?state=opened&confidential=false&per_page=100&page={page}", pat)
        if not batch:
            return issues
        issues.extend(batch)
        page += 1


def gitlab_time(ts: str | None) -> str | None:
    return ts.replace("T", " ").split(".")[0].removesuffix("Z") + " UTC" if ts else None


def backfill(pat: str, pid: str, dry: bool) -> None:
    issues = open_issues(pat, pid)
    print(f"{len(issues)} open issues")
    if dry:
        return
    secret = cluster_secret()
    for i in sorted(issues, key=lambda x: x["iid"]):
        body = {
            "object_kind": "issue",
            "user": {"username": (i.get("author") or {}).get("username")},
            "project": {"path_with_namespace": PROJECT},
            "object_attributes": {
                "iid": i["iid"],
                "title": i["title"],
                "description": i.get("description"),
                "state": "opened",
                "url": i["web_url"],
                "confidential": bool(i.get("confidential")),
                "created_at": gitlab_time(i["created_at"]),
                "updated_at": gitlab_time(i["updated_at"]),
                "action": "open",
            },
            "labels": [{"title": name} for name in i.get("labels", [])],
            "assignees": [{"username": a["username"]} for a in i.get("assignees", [])],
        }
        req = urllib.request.Request(URL, data=json.dumps(body).encode(), method="POST")
        req.add_header("Content-Type", "application/json")
        req.add_header("X-Gitlab-Event", "Issue Hook")
        req.add_header("User-Agent", USER_AGENT)
        req.add_header("X-Gitlab-Token", secret)
        req.add_header("X-Gitlab-Event-UUID", f"backfill-{PROJECT}-{i['iid']}")
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                resp.read()
        except urllib.error.HTTPError as e:
            sys.exit(f"#{i['iid']}: gl-webhook HTTP {e.code}")
        print(f"queued #{i['iid']}")


def main() -> None:
    dry = "--dry-run" in sys.argv
    pat = env_value("GITLAB_ENV")
    pid = urllib.parse.quote(PROJECT, safe="")
    if "--backfill" in sys.argv:
        backfill(pat, pid, dry)
        return
    hooks = call("GET", f"/projects/{pid}/hooks", pat) or []
    existing = next((h for h in hooks if h.get("url") == URL), None)
    if dry:
        print(f"would {'update hook ' + str(existing['id']) if existing else 'create a hook'} -> {URL}")
        return
    body = {"url": URL, "token": cluster_secret(), **EVENTS}
    if existing:
        call("PUT", f"/projects/{pid}/hooks/{existing['id']}", pat, body)
        print(f"updated hook {existing['id']} -> {URL}")
    else:
        hook = call("POST", f"/projects/{pid}/hooks", pat, body)
        print(f"created hook {hook['id']} -> {URL}")


if __name__ == "__main__":
    main()
