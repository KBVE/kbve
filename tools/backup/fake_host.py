"""The kubectl, glab and git that test_scripts.py puts on install-host.sh's PATH. Every call
is a new process, so this imports only what is quick to load."""

import base64
import json
import os
import re
import signal
import sys
import time
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

OLD = ("backup-host", "backup-host-token")
PROJECT = "example/workspace"  # the GitLab project, as REPO names it


def load(path):
    return json.loads(Path(path).read_text())


def access():
    """The namespace, ServiceAccount and CI variable the host rows of targets.json ask for."""
    rows = load(Path(__file__).with_name("targets.json"))["targets"]
    [one] = {
        (a["service_account_namespace"], a["service_account"], a["token"]["ci_variable"]["name"])
        for a in (t["access"] for t in rows if t["runner"] == "BACKUP_RUNNER_HOST")
    }
    return one


def fake(tool, argv, path):
    """One call of `tool`: reads and writes the world at `path`; returns (code, stdout)."""
    w = load(path)
    w["calls"].append([tool, *argv])
    line = " ".join([tool, *argv])
    if w["variables"] and w["late_schedule"]:
        w["schedules"], w["late_schedule"] = [schedule()], False
    fail = w["fail"] or (w["variables"] and w["fail_once_stored"])
    stop = fail and re.search(fail, line)
    code, out = (1, "") if stop else {"kubectl": kubectl, "glab": glab, "git": git}[tool](w, argv)
    Path(path).write_text(json.dumps(w))
    if w["signal"] and re.search(w["signal"][0], line):
        send(w["signal"][1])
    if w["signal_call"] and w["signal_call"][0] == len(w["calls"]):
        send(w["signal_call"][1])
    pause(Path(path))
    return code, out


def pause(path):
    """Holds the run named FAKE_RUN after call FAKE_PAUSE, until the test removes the file."""
    run = os.environ.get("FAKE_RUN")
    if not run:
        return
    count = path.with_name(f"{run}.calls")
    n = int(count.read_text()) + 1 if count.exists() else 1
    count.write_text(str(n))
    if n == int(os.environ["FAKE_PAUSE"]):
        held = path.with_name(f"{run}.held")
        held.touch()
        while held.exists():
            time.sleep(0.01)


def send(name):
    """Ctrl-c reaches the whole foreground group, as a terminal sends it; others the script only."""
    if name == "SIGINT":
        signal.signal(signal.SIGINT, signal.SIG_DFL)
        os.killpg(os.getpgrp(), signal.SIGINT)
        time.sleep(5)
    os.kill(os.getpgrp(), getattr(signal, name))


def git(w, a):
    if w["git"]:
        import subprocess

        r = subprocess.run([w["git"], *a], stdout=subprocess.PIPE, text=True)
        return r.returncode, r.stdout
    assert a[2] in ("fetch", "rev-parse", "diff"), a
    return 0, ""


def kubectl(w, a):
    line = " ".join(a)
    if a[0] == "--kubeconfig":
        token = load(a[1])["users"][0]["user"]["token"]
        claims = json.loads(base64.urlsafe_b64decode(token.split(".")[1] + "=="))
        if claims["bound"] not in w["secrets"]:
            return 1, ""
        if "can-i create pods " in line:
            return (0 if w["wide"] else 1), ""
        if "get pod " in line:
            return (0, w["phase"]) if [a[3], a[6]] in w["pods"] else (1, "")
        if "can-i create pods/" in line:
            return (0 if [a[-1], a[5].removeprefix("pods/")] in w["pods"] else 1), ""
        return 0, ""
    if "get serviceaccount" in line:
        return (0, "x") if a[4] in w["accounts"] else (1, "")
    if a[0] == "create":
        meta = json.load(sys.stdin)["metadata"]
        w["made"] += 1
        name = f"{meta['generateName']}{w['made']}"
        w["secrets"][name] = meta["labels"]
        return 0, f"{name} uid-{w['made']}\n"
    if "create token" in line:
        days = min(int(a[a.index("--duration") + 1][:-1]) // 24, w["max_days"])
        claims = {"exp": int(time.time()) + days * 86400, "bound": a[a.index("--bound-object-name") + 1]}
        body = base64.urlsafe_b64encode(json.dumps(claims).encode()).decode().rstrip("=")
        return 0, f"e30.{body}.SECRETPART\n"
    if "get configmap" in line:
        return 0, "-----BEGIN CERTIFICATE-----\nabc\n"
    if "get secrets -l" in line:
        key, value = a[a.index("-l") + 1].split("=")
        found = [n for n, labels in w["secrets"].items() if labels.get(key) == value]
        return 0, json.dumps({"items": [{"metadata": {"name": n, "resourceVersion": version(w, n)}} for n in found]})
    if "get secret " in line:
        return 0, f"secret/{a[4]}\n" if a[4] in w["secrets"] else ""
    if "annotate secret" in line:
        if a[4] not in w["secrets"]:
            return 1, ""
        w["changed"].append(a[4])
        return 0, ""
    if "delete --raw" in line:
        name = a[2].removeprefix(f"/api/v1/namespaces/{access()[0]}/secrets/")
        if name not in w["secrets"] or json.load(sys.stdin)["preconditions"]["resourceVersion"] != version(w, name):
            return 1, ""
        del w["secrets"][name]
        return 0, "{}"
    if "delete --ignore-not-found" in line:
        w["accounts"] = [x for x in w["accounts"] if x != OLD[0]]
        w["secrets"].pop(OLD[1], None)
        return 0, ""
    raise AssertionError(f"kubectl {line}")


def version(w, name):
    return str(1 + w["changed"].count(name))


def glab(w, a):
    if a[:2] == ["schedule", "create"]:
        w["schedules"].append(schedule())
        return 0, ""
    assert a[0] == "api", a
    method = a[a.index("-X") + 1] if "-X" in a else "GET"
    url = urlsplit(next(x for x in a[1:] if x.startswith("projects/")))
    path = url.path.removeprefix("projects/" + PROJECT.replace("/", "%2F")).strip("/")
    scope = parse_qs(url.query).get("filter[environment_scope]", [None])[0]
    body = json.load(sys.stdin) if "--input" in a else {}
    listed = {"variables": w["variables"], "environments": w["environments"], "jobs": w["jobs"]}
    listed |= {"protected_environments": w["protected"], "pipeline_schedules": w["schedules"]}
    if method == "GET":
        if path == "":
            return 0, '{"default_branch":"main"}'
        if path.startswith("members/all/"):
            return 0, json.dumps({"access_level": w["level"]})
        if path.startswith("pipeline_schedules/"):
            return 0, json.dumps(next(s for s in w["schedules"] if str(s["id"]) == path.split("/")[1]))
        if path.startswith("variables/"):
            same = [v for v in w["variables"] if v["environment_scope"] == scope]
            return (0, json.dumps(same[0])) if same else (1, "")
        if path in w["silent"]:
            return 0, ""
        # Two pages, as `glab api --paginate` prints them.
        return 0, json.dumps(listed[path]) + "[]"
    if path == "environments":
        w["environments"].append({"name": "backup-host"})
    elif path == "protected_environments":
        w["protected"].append(body)
    elif method == "DELETE":
        w["variables"] = [v for v in w["variables"] if v["environment_scope"] != scope]
    else:
        same = [v for v in w["variables"] if v["environment_scope"] == body["environment_scope"]]
        if method == "PUT":
            assert scope == body["environment_scope"]
        if (method == "POST") == bool(same):
            return 1, ""
        w["variables"] = [v for v in w["variables"] if v not in same] + [body]
    return 0, json.dumps(body)


def schedule(**over):
    due = {"key": "BACKUP_HOST", "value": "due", "variable_type": "env_var"}
    return {
        "id": 7, "description": "backup hosts, hourly", "active": True,
        "ref": "refs/heads/main", "cron": "0 * * * *", "cron_timezone": "UTC",
        "variables": [due], "owner": {"id": 1},
    } | over
