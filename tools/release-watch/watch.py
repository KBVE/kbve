# /// script
# requires-python = ">=3.11"
# dependencies = ["pyyaml"]
# ///
import argparse
import concurrent.futures
import functools
import glob
import json
import os
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from functools import partial
from pathlib import Path

import tomllib
import yaml

HERE = os.path.dirname(os.path.abspath(__file__))
# Live pins whose node could not be asked, so a client pin stood in.
ASSUMED = set()
# Pins whose tree is not in this repository yet.
SKIPPED = []
SEMVER = re.compile(r"(\d+)\.(\d+)\.(\d+)([-+][0-9A-Za-z.-]+)?")


def version(s):
    m = SEMVER.search(s or "")
    # Build metadata is not a prerelease; a suffix like -rc.1 or -beta is.
    if not m or (m.group(4) and m.group(4).startswith("-")):
        return None
    return tuple(int(x) for x in m.groups()[:3])


def fetch(url, headers=None):
    req = urllib.request.Request(
        url, headers={"User-Agent": "release-watch", **(headers or {})}
    )
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.read(), r.headers


@functools.cache
def github_token():
    # Optional. Without one the GitHub API answers anonymously, at 60 requests
    # an hour; a full run asks about that many upstreams, so a token is what
    # keeps it from stopping partway. Resolved when first needed, not on import,
    # so loading this module never starts `gh`.
    for name in ("GH_TOKEN", "GITHUB_TOKEN"):
        if os.environ.get(name):
            return os.environ[name]
    try:
        return (
            subprocess.run(
                ["gh", "auth", "token"], capture_output=True, text=True, check=True
            ).stdout.strip()
            or None
        )
    except (OSError, subprocess.CalledProcessError):
        return None


def github_versions(repo):
    # Releases rather than /releases/latest: projects that maintain several
    # lines (kubevirt, kubernetes) mark whichever shipped last as latest.
    h = {"Accept": "application/vnd.github+json"}
    if token := github_token():
        h["Authorization"] = f"Bearer {token}"
    body, _ = fetch(f"https://api.github.com/repos/{repo}/releases?per_page=100", h)
    out = own_versions(
        r["tag_name"]
        for r in json.loads(body)
        if not r["draft"] and not r["prerelease"]
    )
    if not out:
        # Some projects tag without publishing releases.
        body, _ = fetch(f"https://api.github.com/repos/{repo}/tags?per_page=100", h)
        out = own_versions(t["name"] for t in json.loads(body))
    return out


def own_versions(tags):
    # A path in the tag is a component's own line: buildkit's dockerfile/1.29.0.
    return [v for v in (version(t) for t in tags if "/" not in t) if v]


def helm_versions(repo, chart):
    if repo.startswith("oci://"):
        return oci_versions(repo.removeprefix("oci://"), chart)
    body, _ = fetch(repo.rstrip("/") + "/index.yaml")
    entries = yaml.safe_load(body).get("entries", {}).get(chart, [])
    return [v for v in (version(e["version"]) for e in entries) if v]


def oci_versions(repo, chart):
    host, _, path = repo.partition("/")
    path = f"{path}/{chart}" if not path.endswith(f"/{chart}") else path
    api = "registry-1.docker.io" if host == "docker.io" else host
    url = f"https://{api}/v2/{path}/tags/list?n=1000"
    try:
        body, _ = fetch(url)
    except urllib.error.HTTPError as e:
        if e.code != 401:
            raise
        # Anonymous pull token, from wherever the registry's challenge points.
        params = dict(re.findall(r'(\w+)="([^"]*)"', e.headers["WWW-Authenticate"]))
        q = urllib.parse.urlencode(
            {"service": params.get("service", ""), "scope": f"repository:{path}:pull"}
        )
        tok, _ = fetch(f"{params['realm']}?{q}")
        tok = json.loads(tok)
        body, _ = fetch(
            url,
            {"Authorization": f"Bearer {tok.get('token') or tok.get('access_token')}"},
        )
    return [v for v in (version(t) for t in json.loads(body).get("tags") or []) if v]


def scan_applications(root):
    found = {}
    for f in glob.glob(f"{glob.escape(str(root))}/kube/**/*.y*ml", recursive=True):
        try:
            docs = list(yaml.safe_load_all(Path(f).read_text()))
        except yaml.YAMLError:
            continue
        for d in docs:
            if not isinstance(d, dict) or d.get("kind") != "Application":
                continue
            spec = d.get("spec") or {}
            for s in spec.get("sources") or [spec.get("source") or {}]:
                rev, repo = s.get("targetRevision", ""), s.get("repoURL", "")
                if not version(rev):
                    continue
                rel = os.path.relpath(f, root)
                if s.get("chart"):
                    found.setdefault(
                        s["chart"], (rev, rel, partial(helm_versions, repo, s["chart"]))
                    )
                elif m := re.match(r"https://github\.com/([^/]+/[^/.]+)", repo):
                    name = m.group(1).split("/")[1]
                    found.setdefault(
                        name, (rev, rel, partial(github_versions, m.group(1)))
                    )
    return found


@functools.cache
def node_info():
    return json.loads(
        subprocess.run(
            ["kubectl", "--request-timeout=10s", "get", "nodes", "-o", "json"],
            capture_output=True,
            text=True,
            check=True,
            timeout=15,
        ).stdout
    )["items"][0]["status"]["nodeInfo"]


def live_version(kind):
    try:
        return node_info()["osImage" if kind == "talos" else "kubeletVersion"]
    except (OSError, subprocess.SubprocessError, ValueError, KeyError, IndexError):
        return None


def tree(pin):
    # The top-level path a pin depends on: where its file lives, unless it names
    # another.
    return pin.get("requires") or pin["file"].split("/")[0]


def dormant(root, pin):
    return not Path(root, tree(pin)).exists()


def load_pins():
    return tomllib.loads(Path(HERE, "watch.toml").read_text())["pin"]


def missing_files(root, pins):
    return sorted(
        {
            p["file"]
            for p in pins
            if dormant(root, p) or not Path(root, p["file"]).is_file()
        }
    )


def source_root(path):
    """Validate --source-root from the filesystem alone, before any query."""
    # An empty path would otherwise mean the current directory.
    if not path or not os.path.exists(path):
        raise argparse.ArgumentTypeError(f"source root does not exist: {path!r}")
    if not os.path.isdir(path):
        raise argparse.ArgumentTypeError(f"source root is not a directory: {path!r}")
    root = os.path.abspath(path)
    # A partial tree would give a report that silently leaves components out.
    missing = [] if os.path.isdir(os.path.join(root, "kube")) else ["kube/"]
    missing += missing_files(root, [p for p in load_pins() if tree(p) == "kube"])
    if missing:
        raise argparse.ArgumentTypeError(
            f"source root is not compatible, missing: {', '.join(missing)}"
        )
    return root


def pin_root(root, source, pin):
    return source if source and tree(pin) == "kube" else root


def scan_pins(root, source=None):
    found = {}
    for p in load_pins():
        base = pin_root(root, source, p)
        if dormant(base, p):
            SKIPPED.append(p["name"])
            continue
        cur = live_version(p["live"]) if "live" in p else None
        where = "cluster"
        if cur is None:
            if "live" in p:
                ASSUMED.add(p["name"])
            m = re.search(p["match"], Path(base, p["file"]).read_text())
            cur, where = (m.group(1) if m else None), p["file"]
        found[p["name"]] = (cur, where, partial(github_versions, p["github"]))
    return found


def fmt(v):
    return ".".join(map(str, v)) if v else "-"


def compare(source=None, require_complete=False):
    root = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.strip()
    if source:
        # Opting in asks for a whole report, so nothing is skipped here either.
        pins = [p for p in load_pins() if tree(p) != "kube"]
        if missing := missing_files(root, pins):
            sys.exit(f"watch.py: checkout is missing: {', '.join(missing)}")
    if require_complete:
        unreadable = 0
        for p in load_pins():
            base = pin_root(root, source, p)
            unreadable += dormant(base, p) or not Path(base, p["file"]).is_file()
        if unreadable:
            # A count only: this reaches logs, and a path could be private.
            sys.exit(
                f"watch.py: --require-complete: {unreadable} configured pins "
                "cannot be read; nothing was queried"
            )
    targets = {**scan_applications(source or root), **scan_pins(root, source)}
    # Once, before the threads below all ask for it at the same moment.
    github_token()

    def resolve(item):
        name, (cur, where, lookup) = item
        try:
            return name, cur, where, lookup(), None
        except Exception as e:  # noqa: BLE001 -- one unreachable upstream must not hide the rest
            return name, cur, where, [], str(e)[:60]

    with concurrent.futures.ThreadPoolExecutor(8) as pool:
        results = list(pool.map(resolve, targets.items()))

    order = {"major": 0, "minor": 1, "patch": 2, "": 3, "?": 4}
    rows = []
    for name, cur, where, versions, err in results:
        c = version(cur)
        latest = max(versions, default=None)
        same_minor = max((v for v in versions if c and v[:2] == c[:2]), default=None)
        if err or not c or not latest:
            gap = "?"
        elif latest[0] > c[0]:
            gap = "major"
        elif latest[:2] > c[:2]:
            gap = "minor"
        elif latest > c:
            gap = "patch"
        else:
            gap = ""
        patch = (
            fmt(same_minor)
            if same_minor and c and same_minor > c and gap != "patch"
            else ""
        )
        rows.append((order[gap], name, fmt(c), fmt(latest), gap, patch, err or where))

    rows.sort()
    return rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", action="store_true")
    ap.add_argument(
        "--source-root",
        type=source_root,
        metavar="DIR",
        help=(
            "read the kube/ Application manifests, and every pin that depends "
            "on kube (by file or requires), from this local directory; all "
            "other pins still come from this checkout. It chooses what is sent "
            "in upstream queries (chart repository URLs, GitHub repository "
            "names) and what is reported, and your local cluster may be asked "
            "its versions, so pass only data you trust and that is appropriate "
            "to query and publish"
        ),
    )
    ap.add_argument(
        "--require-complete",
        action="store_true",
        help=(
            "fail before anything is queried, instead of skipping, if any "
            "configured pin cannot be read"
        ),
    )
    args = ap.parse_args()
    rows = compare(args.source_root, args.require_complete)
    if SKIPPED:
        # stderr: --json has to stay parseable.
        print(
            f"{len(SKIPPED)} pins skipped, their tree is not in this repository yet",
            file=sys.stderr,
        )
    if args.json:
        # Without `source`: it is a path in the tree, and the page is public.
        keys = ("name", "current", "latest", "behind", "patch")
        print(
            json.dumps(
                [{**dict(zip(keys, r[1:6])), "assumed": r[1] in ASSUMED} for r in rows]
            )
        )
        return
    head = ("component", "current", "latest", "behind", "patch", "source")
    widths = [
        max(len(str(r[i + 1])) for r in rows + [(0, *head)])
        for i in range(len(head) - 1)
    ]
    print("  ".join(h.ljust(w) for h, w in zip(head, widths)) + "  " + head[-1])
    for r in rows:
        print("  ".join(str(x).ljust(w) for x, w in zip(r[1:], widths)) + "  " + r[-1])
    behind = sum(1 for r in rows if r[4] in ("major", "minor", "patch"))
    print(f"\n{behind} of {len(rows)} behind upstream")


if __name__ == "__main__":
    main()
