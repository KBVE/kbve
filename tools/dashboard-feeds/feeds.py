"""Regenerates the dashboard feeds.

deps, releases, security and platform need only local tools and public registries; releases reads the tags of a
full clone. ci-health, activity and kanban read this repository's GitHub API (a token from the environment, or gh
locally). The workspace report is built by services/graph, not here. The json files are
read as static files by kbve.com and KBVE Desktop. security and releases are
proto3 JSON of kbve.feeds.v1; the rest are a contract with apps/kbve/web
(homeService.ts and each page's component). Every transform here is a pure function over the
raw tool output so the contract can be tested without running the tools.
"""

import argparse
import concurrent.futures
import datetime
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "apps/kbve/web/public/data/dashboard"

SEMVER = re.compile(r"(\d+)\.(\d+)\.(\d+)([-+][0-9A-Za-z.-]+)?")

# Order is what the site prints: an actionable state sorts above a quiet one.
STATES = [
    "tag-pending",
    "changes-unreleased",
    "manifest-behind",
    "no-version",
    "never-released",
    "current",
]
WAITING = {"tag-pending", "changes-unreleased"}

PIPELINE_LANE = {
    "docker": "docker",
    "crates": "crates",
    "npm": "npm",
    "python": "python",
    "godot": "godot",
    "unity": "unity",
    "vite_game": "web-game",
    "unreal_game": "unreal-game",
    "ue5_server": "ue5-server",
    "unreal": "unreal-plugin",
    "mobile": "mobile",
}


class FeedError(Exception):
    pass


def now_utc():
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def need(tool, hint):
    if shutil.which(tool) is None:
        raise FeedError(f"{tool} is not installed ({hint})")


def run(cmd, ok=(0,), **kw):
    p = subprocess.run(cmd, capture_output=True, text=True, cwd=ROOT, **kw)
    if p.returncode not in ok:
        raise FeedError(f"{' '.join(cmd)} exited {p.returncode}: {p.stderr.strip()[:400]}")
    return p.stdout


def report(raw, source, *keys):
    """The JSON object a tool printed; a failure it printed instead must not read as nothing found."""
    try:
        data = json.loads(raw)
    except json.JSONDecodeError as e:
        raise FeedError(f"{source} answered no JSON: {e}")
    if not isinstance(data, dict) or "error" in data:
        raise FeedError(f"{source} answered an error: {str(raw).strip()[:400]}")
    if missing := [k for k in keys if not isinstance(data.get(k), dict)]:
        raise FeedError(f"{source} answered without {', '.join(missing)}")
    return data


def semver(s):
    m = SEMVER.search(s or "")
    if not m:
        return None
    return tuple(int(x) for x in m.groups()[:3])


def is_major(current, latest):
    c, l = semver(current), semver(latest)
    return bool(c and l and l[0] > c[0])


def bump(current, latest):
    c, l = semver(current), semver(latest)
    if not c or not l:
        return None
    for kind, a, b in zip(("major", "minor", "patch"), c, l):
        if a != b:
            return kind
    return None


# Cargo's and npm's caret rule, not the first digit: below 1.0 the leftmost
# non-zero part is the one that breaks, so 0.14 -> 0.15 is not a drop-in.
def is_breaking(current, latest):
    c, l = semver(current), semver(latest)
    if not c or not l:
        return False
    if c[0] or l[0]:
        return c[0] != l[0]
    if c[1] or l[1]:
        return c[1] != l[1]
    return c[2] != l[2]


def drift(current, latest):
    return {
        "major": is_major(current, latest),
        "bump": bump(current, latest),
        "breaking": is_breaking(current, latest),
    }


def rel(path):
    try:
        return Path(path).resolve().relative_to(ROOT).as_posix()
    except ValueError:
        return str(path)


def counts(items):
    return {
        "count": len(items),
        "major": sum(i["major"] for i in items),
        "breaking": sum(i["breaking"] for i in items),
    }


def write_feed(name, data):
    OUT.mkdir(parents=True, exist_ok=True)
    tmp = OUT / f".{name}.json.tmp"
    # No trailing newline and 2-space indent: the committed feeds are written
    # that way, so a regeneration diffs on content rather than whitespace.
    try:
        tmp.write_text(json.dumps(data, indent=2))
        tmp.replace(OUT / f"{name}.json")
    finally:
        tmp.unlink(missing_ok=True)


# --- deps -----------------------------------------------------------------


# pnpm prints an NDJSON notice ahead of the document when it thinks an agent
# is driving it; the report is the one object that is not a message.
def parse_outdated(raw):
    raw = (raw or "").strip()
    start = raw.find("\n{") if raw.startswith('{"type":"message"') else -1
    data = report(raw[start + 1 :], "pnpm outdated")
    if bad := [n for n, v in data.items() if not isinstance(v, dict)]:
        raise FeedError(f"pnpm outdated answered no versions for {', '.join(bad[:5])}")
    return data


def transform_node(outdated):
    items = []
    for name, v in sorted(outdated.items()):
        current, latest = v.get("current"), v.get("latest")
        if not current or not latest:
            continue
        items.append(
            {
                "name": name,
                "current": current,
                "wanted": v.get("wanted") or current,
                "latest": latest,
                "type": v.get("dependencyType") or "dependencies",
                **drift(current, latest),
                "deprecated": bool(v.get("isDeprecated")),
                "dependents": sorted({rel(d["location"]) for d in v.get("dependentPackages") or [] if d.get("location")}),
            }
        )
    return {**counts(items), "items": items}


def sparse_path(name):
    n = name.lower()
    if len(n) <= 2:
        return f"{len(n)}/{n}"
    if len(n) == 3:
        return f"3/{n[0]}/{n}"
    return f"{n[:2]}/{n[2:4]}/{n}"


def latest_stable(index_text):
    best = None
    for line in index_text.splitlines():
        if not line.strip():
            continue
        v = json.loads(line)
        sv = semver(v["vers"])
        if v.get("yanked") or sv is None or "-" in v["vers"]:
            continue
        if best is None or sv > best[0]:
            best = (sv, v["vers"])
    return best[1] if best else None


def direct_registry_deps(meta):
    """Resolved (name, version) of every registry crate a workspace member names itself."""
    pkgs = {p["id"]: p for p in meta["packages"]}
    members = set(meta["workspace_members"])
    seen = {}
    for node in meta["resolve"]["nodes"]:
        if node["id"] not in members:
            continue
        for dep in node["deps"]:
            p = pkgs[dep["pkg"]]
            if (p.get("source") or "").startswith("registry+"):
                seen.setdefault(p["name"], set()).add(p["version"])
    return seen


def registry_dependents(meta):
    """name -> workspace member directories that name the registry crate directly."""
    pkgs = {p["id"]: p for p in meta["packages"]}
    members = set(meta["workspace_members"])
    out = {}
    for node in meta["resolve"]["nodes"]:
        if node["id"] not in members:
            continue
        where = rel(Path(pkgs[node["id"]]["manifest_path"]).parent)
        for dep in node["deps"]:
            p = pkgs[dep["pkg"]]
            if (p.get("source") or "").startswith("registry+"):
                out.setdefault(p["name"], set()).add(where)
    return out


def transform_rust(resolved, latest, dependents=None):
    """resolved: name -> versions in use; latest: name -> newest stable, or None if unknown."""
    dependents = dependents or {}
    items = []
    for name in sorted(resolved):
        lat = latest.get(name)
        # Oldest in use, because that is the one an upgrade pass has to move.
        current = min(resolved[name], key=lambda v: semver(v) or (0, 0, 0))
        c, l = semver(current), semver(lat)
        if c is None or l is None or l <= c:
            continue
        items.append(
            {
                "name": name,
                "current": current,
                "latest": lat,
                **drift(current, lat),
                "dependents": sorted(dependents.get(name, ())),
            }
        )
    return {**counts(items), "items": items}


def fetch_latest(names):
    # The sparse index is what cargo itself reads, and needs no credentials.
    # cargo-outdated was the first choice but resolves a scratch copy without
    # Cargo.lock, which this workspace cannot do (bevy_db pins wasm-bindgen
    # =0.2.127 while bevy_chat wants ^0.2.130), so it exits 1 with no output.
    def one(name):
        url = "https://index.crates.io/" + sparse_path(name)
        req = urllib.request.Request(url, headers={"User-Agent": "kbve-dashboard-feeds"})
        for attempt in range(3):
            try:
                with urllib.request.urlopen(req, timeout=30) as r:
                    return name, latest_stable(r.read().decode())
            except urllib.error.HTTPError as e:
                if e.code == 404:
                    return name, None
                if attempt == 2:
                    raise FeedError(f"crates.io index answered {e.code} for {name}")
            except OSError as e:
                if attempt == 2:
                    raise FeedError(f"crates.io index unreachable for {name}: {e}")
    with concurrent.futures.ThreadPoolExecutor(max_workers=16) as pool:
        return dict(pool.map(one, sorted(names)))


def build_deps():
    need("pnpm", "proto install pnpm")
    need("cargo", "proto install rust")
    # pnpm exits 1 when anything is outdated, which is the normal case.
    node_raw = run(["pnpm", "outdated", "-r", "--format", "json"], ok=(0, 1))
    node = transform_node(parse_outdated(node_raw))
    meta = json.loads(run(["cargo", "metadata", "--format-version", "1", "--locked"]))
    resolved = direct_registry_deps(meta)
    if not resolved:
        raise FeedError("cargo metadata named no registry crate")
    rust = transform_rust(resolved, fetch_latest(resolved), registry_dependents(meta))
    return {
        "schema": 2,
        "generated_at": now_utc(),
        "node": node,
        "rust": rust,
        "total": node["count"] + rust["count"],
        "major_total": node["major"] + rust["major"],
        "breaking_total": node["breaking"] + rust["breaking"],
    }


# --- releases -------------------------------------------------------------


def frontmatter(text):
    parts = text.split("\n---", 2)
    if not text.startswith("---") or len(parts) < 2:
        return {}
    out, key = {}, None
    for line in parts[0].splitlines()[1:]:
        m = re.match(r"^([a-z_]+):\s*(.*)$", line)
        if m:
            key = m.group(1)
            val = m.group(2).strip().strip('"')
            out[key] = val if val else []
        elif key and isinstance(out.get(key), list):
            li = re.match(r"^\s+-\s+(.*)$", line)
            if li:
                out[key].append(li.group(1).strip().strip('"'))
    return out


def lane_for_path(path):
    # Only for a version.toml no project doc claims; the doc's pipeline is the
    # authority where there is one.
    d = ROOT / path
    parent = d.parent
    if path.startswith("crates/"):
        return "crates"
    if path.startswith("packages/"):
        return "npm"
    if "desktop" in path or (parent / "src-tauri").exists():
        return "desktop"
    if (parent / "Dockerfile").exists():
        return "docker"
    if (parent / "pyproject.toml").exists():
        return "python"
    if (parent / "package.json").exists():
        return "web-game" if path.startswith("apps/") else "npm"
    return "other"


def classify(manifest, released, commits_since):
    if manifest is None:
        return "no-version"
    if released is None:
        return "never-released"
    m, r = semver(manifest), semver(released)
    if m is None or r is None:
        return "no-version"
    if m > r:
        return "tag-pending"
    if m < r:
        return "manifest-behind"
    return "changes-unreleased" if (commits_since or 0) > 0 else "current"


def tag_versions(tags, names):
    """Latest tagged version per name, for tags like name-v1.2.3, name@1.2.3 or name/v1.2.3."""
    out = {}
    for tag in tags:
        m = re.match(r"^(.+?)(?:-v|-|@v?|/v?)(\d+\.\d+\.\d+.*)$", tag)
        if not m or m.group(1) not in names or semver(m.group(2)) is None:
            continue
        name, ver = m.group(1), m.group(2)
        if name not in out or semver(ver) > semver(out[name][0]):
            out[name] = (ver, tag)
    return out


def deployed_version(image, yaml_paths):
    """Highest tag of `image` found in the deployment manifests that run it."""
    best = None
    pat = re.compile(r"image:\s*" + re.escape(image) + r":([0-9][\w.\-]*)")
    for p in yaml_paths:
        f = ROOT / p
        if not f.is_file():
            continue
        for m in pat.finditer(f.read_text()):
            if semver(m.group(1)) and (best is None or semver(m.group(1)) > semver(best)):
                best = m.group(1)
    return best


def build_rows(entries):
    rows = []
    for e in entries:
        manifest, released = e["manifest"], e["released"]
        state = classify(manifest, released, e["commits_since"])
        rows.append(
            {
                "project": e["project"],
                "lanes": e["lanes"],
                "manifest": manifest,
                "released": released,
                "commits_since": e["commits_since"] if released else None,
                "state": state,
            }
        )
    rows.sort(key=lambda r: (STATES.index(r["state"]), r["project"]))
    return rows


def summarize_releases(rows):
    summary = {s: 0 for s in STATES}
    lanes = {}
    for r in rows:
        summary[r["state"]] += 1
        for lane in r["lanes"]:
            l = lanes.setdefault(lane, {"total": 0, "waiting": 0})
            l["total"] += 1
            l["waiting"] += r["state"] in WAITING
    lanes = dict(sorted(lanes.items(), key=lambda kv: (-kv[1]["total"], kv[0])))
    return {
        "summary": summary,
        "lanes": lanes,
        "rows": rows,
        "total": len(rows),
        "waiting": sum(1 for r in rows if r["state"] in WAITING),
    }


def git(*args):
    return run(["git", *args]).strip()


def release_ref(toml_path, released):
    # The commit that wrote the released version into version.toml: the oldest
    # hit, because a later one is the bump that moved away from it.
    out = git("log", "-S" + f'version = "{released}"', "--format=%H", "--", toml_path)
    hits = out.splitlines()
    return hits[-1] if hits else None


def project_id(path, ids):
    d = str(Path(path).parent)
    if d in ids:
        return ids[d]
    # Nested manifests (apps/rareicon/server) are not moon projects, and their
    # basename alone collides with every other `server`.
    return "-".join(Path(d).parts[-2:])


def build_releases():
    need("git", "required to read tags and history")
    need("moon", "proto install moon")
    ids = {p["source"]: p["id"] for p in json.loads(run(["moon", "query", "projects"]))["projects"]}
    shallow = git("rev-parse", "--is-shallow-repository") == "true"
    docs = {}
    for f in sorted((ROOT / "docs/project").glob("*.mdx")):
        fm = frontmatter(f.read_text())
        if fm.get("version_toml"):
            docs.setdefault(fm["version_toml"], []).append(fm)
    tags = git("tag", "--list").splitlines()
    entries, names = [], {}
    for path in git("ls-files", "--", "*version.toml").splitlines():
        if not path.endswith("/version.toml"):
            continue
        cfg = tomllib.loads((ROOT / path).read_text())
        # tools/ are run in place and never shipped, so a release row for one
        # would sit at never-released forever.
        if cfg.get("publish") is False or path.startswith("tools/"):
            continue
        project = project_id(path, ids)
        fms = docs.get(path, [])
        lanes = []
        for fm in fms:
            lane = PIPELINE_LANE.get(fm.get("pipeline", ""))
            if lane and lane not in lanes:
                lanes.append(lane)
        if not lanes:
            lanes = [lane_for_path(path)]
        entry = {"project": project, "path": path, "lanes": lanes, "fms": fms, "manifest": cfg.get("version"), "released": None, "commits_since": None}
        entries.append(entry)
        names.setdefault(project, []).append(entry)
    tagged = tag_versions(tags, set(names))
    for e in entries:
        if e["project"] in tagged:
            ver, tag = tagged[e["project"]]
            e["released"] = ver
            e["commits_since"] = int(git("rev-list", "--count", f"{tag}..HEAD", "--", str(Path(e["path"]).parent)))
            continue
        # A project without a tag has no release to count from, so what a
        # deployment manifest runs is the evidence that a version was built and shipped.
        for fm in e["fms"]:
            image = fm.get("image")
            yamls = [y for y in [fm.get("deployment_yaml")] + (fm.get("deployment_yamls") or []) if isinstance(y, str) and y]
            if image and yamls:
                ver = deployed_version(image, yamls)
                if ver:
                    e["released"] = ver
                    break
        if e["released"]:
            ref = release_ref(e["path"], e["released"])
            span = f"{ref}..HEAD" if ref else "HEAD"
            # Past a shallow boundary the release commit cannot be found, and
            # counting from HEAD instead would report every commit as new.
            if not ref and shallow:
                raise FeedError(f"{e['project']} {e['released']} predates this shallow checkout; run git fetch --unshallow")
            e["commits_since"] = int(git("rev-list", "--count", span, "--", str(Path(e["path"]).parent)))
    if not ids or not entries:
        raise FeedError("no project was read from moon or git")
    rows = build_rows(entries)
    return {"generated_at": now_utc(), **summarize_releases(rows)}


# --- security -------------------------------------------------------------

SEVERITIES = ["critical", "high", "medium", "low", "info"]
NPM_SEVERITY = {"critical": "critical", "high": "high", "moderate": "medium", "low": "low", "info": "info"}
CVSS_WEIGHT = {
    "AV": {"N": 0.85, "A": 0.62, "L": 0.55, "P": 0.2},
    "AC": {"L": 0.77, "H": 0.44},
    "UI": {"N": 0.85, "R": 0.62},
    "C": {"H": 0.56, "L": 0.22, "N": 0.0},
}


def roundup(x):
    n = round(x * 100000)
    return n / 100000.0 if n % 10000 == 0 else (n // 10000 + 1) / 10.0


def cvss3_score(vector):
    """Base score of a CVSS:3.x vector, or None for anything else."""
    if not vector or not vector.startswith("CVSS:3"):
        return None
    m = dict(p.split(":", 1) for p in vector.split("/")[1:])
    try:
        changed = m["S"] == "C"
        pr = {"N": 0.85, "L": 0.68 if changed else 0.62, "H": 0.5 if changed else 0.27}[m["PR"]]
        iss = 1 - (1 - CVSS_WEIGHT["C"][m["C"]]) * (1 - CVSS_WEIGHT["C"][m["I"]]) * (1 - CVSS_WEIGHT["C"][m["A"]])
        impact = 7.52 * (iss - 0.029) - 3.25 * (iss - 0.02) ** 15 if changed else 6.42 * iss
        expl = 8.22 * CVSS_WEIGHT["AV"][m["AV"]] * CVSS_WEIGHT["AC"][m["AC"]] * pr * CVSS_WEIGHT["UI"][m["UI"]]
    except KeyError:
        return None
    if impact <= 0:
        return 0.0
    return roundup(min(1.08 * (impact + expl), 10) if changed else min(impact + expl, 10))


def severity_from_score(score):
    if score >= 9.0:
        return "critical"
    if score >= 7.0:
        return "high"
    if score >= 4.0:
        return "medium"
    return "low" if score > 0 else "info"


# An entry of .cargo/audit.toml's ignore array or pnpm-workspace.yaml's
# auditConfig.ignoreGhsas, with the comment on its line.
IGNORE_ENTRY = re.compile(r'^\s*(?:-\s*)?"?((?:RUSTSEC|GHSA)-[0-9A-Za-z-]+)"?,?[ \t]*(?:#[ \t]*(.*?))?[ \t]*$', re.M)


def ignore_list(text, source, ids=None):
    """The reviewed advisories an ignore list skips; one without a reason is an error. The feed is public, so it only counts them."""
    reasons = {m[1]: m[2] for m in IGNORE_ENTRY.finditer(text)}
    rows = [{"id": i, "reason": reasons.get(i)} for i in (reasons if ids is None else ids)]
    if bare := [r["id"] for r in rows if not r["reason"]]:
        raise FeedError(f"{source}: no reason comment for {', '.join(bare)}")
    return rows


def ecosystem(advisories, accepted=()):
    sev = {s: 0 for s in SEVERITIES}
    for a in advisories:
        sev[a["severity"]] += 1
    # The page groups by package and says what to move to, so each row keeps
    # the locked version it was found at and, when the audit names one, the
    # range that fixes it.
    rows = [{k: v for k, v in a.items() if v not in (None, "")} | {"url": a.get("url") or ""} for a in advisories]
    return {"total": len(rows), "severities": sev, "advisories": rows, "accepted": len(accepted)}


def transform_npm_audit(audit, accepted=()):
    """One row per affected version, as the committed feed has it: the same advisory in two majors is two fixes."""
    skip = {a["id"] for a in accepted}
    rows = []
    for adv in audit["advisories"].values():
        if adv.get("github_advisory_id") in skip:
            continue
        if not adv["findings"]:
            raise FeedError(f"pnpm audit names no version for advisory {adv['id']}")
        for ver in sorted({f["version"] for f in adv["findings"]}):
            rows.append(
                {
                    "id": str(adv["id"]),
                    "title": adv["title"],
                    "severity": NPM_SEVERITY.get(adv["severity"], "info"),
                    "package": adv["module_name"],
                    "url": adv.get("url") or "",
                    "version": ver,
                    "fix": adv.get("patched_versions") or "",
                }
            )
    return ecosystem(sorted(rows, key=lambda r: (SEVERITIES.index(r["severity"]), r["package"], r["id"], r["version"])), accepted)


def transform_cargo_audit(audit, accepted=()):
    skip = {a["id"] for a in accepted}
    rows = []
    for v in audit["vulnerabilities"]["list"]:
        a = v["advisory"]
        if a["id"] in skip:
            continue
        score = cvss3_score(a.get("cvss"))
        # RustSec rates only some advisories; medium is the middle of the
        # scale rather than a claim, and the same default the old feed used.
        rows.append(
            {
                "id": a["id"],
                "title": a["title"],
                "severity": severity_from_score(score) if score is not None else "medium",
                "package": v["package"]["name"],
                "url": a.get("url"),
                "version": v["package"]["version"],
                "fix": " or ".join((v.get("versions") or {}).get("patched") or []),
            }
        )
    for kind, items in audit["warnings"].items():
        for w in items:
            a = w.get("advisory") or {}
            pkg = w["package"]
            rows.append(
                {
                    "id": a.get("id") or f"{kind}:{pkg['name']}@{pkg['version']}",
                    "title": a.get("title") or f"{pkg['name']} {pkg['version']} is {kind}",
                    "severity": "info",
                    "package": pkg["name"],
                    "url": a.get("url"),
                    "version": pkg["version"],
                    "kind": kind,
                }
            )
    return ecosystem(sorted(rows, key=lambda r: (SEVERITIES.index(r["severity"]), r["package"], r["id"], r["version"])), accepted)


def npm_audit(raw):
    audit = report(raw, "pnpm audit", "advisories", "metadata")
    if not audit["metadata"].get("totalDependencies"):
        raise FeedError("pnpm audit read no package")
    return audit


def cargo_audit(raw):
    audit = report(raw, "cargo audit", "vulnerabilities", "warnings", "lockfile")
    if not isinstance(audit["vulnerabilities"].get("list"), list):
        raise FeedError("cargo audit answered without a vulnerability list")
    if not audit["lockfile"].get("dependency-count"):
        raise FeedError("cargo audit read no package")
    return audit


def ignore_text(path):
    """An ignore list's text; a tree without the file accepts no advisory."""
    return path.read_text() if path.is_file() else ""


def build_security():
    need("pnpm", "proto install pnpm")
    need("cargo-audit", "cargo install cargo-audit --locked")
    # Both exit 1 when they find anything, which is the normal case.
    npm_ok = ignore_list(ignore_text(ROOT / "pnpm-workspace.yaml"), "pnpm-workspace.yaml")
    cargo_toml = ignore_text(ROOT / ".cargo/audit.toml")
    cargo_ok = ignore_list(cargo_toml, ".cargo/audit.toml", tomllib.loads(cargo_toml).get("advisories", {}).get("ignore", []))
    npm = transform_npm_audit(npm_audit(run(["pnpm", "audit", "--json"], ok=(0, 1))), npm_ok)
    cargo = transform_cargo_audit(cargo_audit(run(["cargo", "audit", "--json"], ok=(0, 1))), cargo_ok)
    ecosystems = {"npm": npm, "cargo": cargo}
    # codeql, dependabot and python are absent rather than zero: this reads the
    # two local audits and no GitHub alert API, so there is no scanner behind
    # them here, and a 0 would read as a clean bill of health.
    summary = {s: sum(e["severities"][s] for e in ecosystems.values()) for s in SEVERITIES}
    return {"generated_at": now_utc(), "summary": summary, "ecosystems": ecosystems}


# --- platform -------------------------------------------------------------

BEHIND = ("major", "minor", "patch")


def transform_platform(rows):
    items = [
        {
            "name": r["name"],
            "current": r["current"],
            "latest": r["latest"],
            "behind": r["behind"] if r["behind"] in BEHIND else None,
            "patch": r["patch"] or None,
            "assumed": r["assumed"],
        }
        for r in rows
        if r["behind"] != "?"
    ]
    return {
        "schema": 1,
        "generated_at": now_utc(),
        "total": len(items),
        "behind": {b: sum(i["behind"] == b for i in items) for b in BEHIND},
        # Counted rather than dropped: an upstream that could not be read is not
        # one that is current.
        "unread": sorted(r["name"] for r in rows if r["behind"] == "?"),
        "items": items,
    }


def build_platform():
    # uv brings PyYAML itself; without it the interpreter has to have it.
    runner = ["uv", "run", "--quiet", "--script"] if shutil.which("uv") else [sys.executable]
    # A skipped pin exits 0 otherwise, and a partial answer would replace a whole feed.
    out = run([*runner, "tools/release-watch/watch.py", "--json", "--require-complete"])
    feed = transform_platform(json.loads(out))
    # Mostly unread is a rate limit or an outage; last week's answer is better.
    if not feed["total"] or len(feed["unread"]) * 4 > feed["total"] + len(feed["unread"]):
        raise FeedError(f"{len(feed['unread'])} upstreams could not be read")
    return feed


# --- github (ci-health, activity, kanban) -----------------------------------

GITHUB_API = os.environ.get("GITHUB_API_URL", "https://api.github.com")
GITHUB_WEB = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
# The repository the feeds describe; Actions names it in GITHUB_REPOSITORY.
GITHUB_REPO = "KBVE/kbve"
# Set once anonymous access has been refused, so the other pages of a feed do
# not each spend a request (and the shared per-address quota) to learn it again.
ANONYMOUS_REFUSED = False
WINDOW_DAYS = 7
# A listing of workflow runs stops at this many, however many there are.
RUNS_CAP = 1000
CI_STATUS = {
    "success": "success",
    "failure": "failure",
    "timed_out": "failure",
    "startup_failure": "failure",
    "cancelled": "cancelled",
    "skipped": "skipped",
}


def parse_ts(s):
    return datetime.datetime.fromisoformat(s.replace("Z", "+00:00")) if s else None


def iso_z(dt):
    return dt.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def github_repo():
    repo = os.environ.get("GITHUB_REPOSITORY") or GITHUB_REPO
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo) or {".", ".."} & set(repo.split("/")):
        raise FeedError(f"GITHUB_REPOSITORY is not owner/name: {repo!r}")
    return repo


def gh_page(path, params):
    """One page of a GitHub list endpoint of this repository.

    Order is: a token from the environment (GH_TOKEN, or the GITHUB_TOKEN
    Actions provides), then anonymous, then gh. The repository is public, so
    anonymous works until the per-address quota runs out or a list passes its
    tenth page, and gh is what a developer's machine falls back to; a token is
    never read from disk or echoed.
    """
    global ANONYMOUS_REFUSED
    endpoint = f"repos/{github_repo()}/{path}?{urllib.parse.urlencode(params)}"
    headers = {
        "User-Agent": "kbve-dashboard-feeds",
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"
    if token or not ANONYMOUS_REFUSED:
        try:
            with urllib.request.urlopen(urllib.request.Request(f"{GITHUB_API}/{endpoint}", headers=headers), timeout=30) as r:
                return json.loads(r.read().decode())
        except urllib.error.HTTPError as e:
            e.close()
            # Anonymous traffic is refused for the address's quota (403, 429),
            # for a page past the tenth of a long list (422), or when the
            # repository is not public (401, 404); gh is signed in and has none
            # of those limits.
            if token or e.code not in (401, 403, 404, 422, 429) or shutil.which("gh") is None:
                hint = "check that the token may read this repository" if token else "set GH_TOKEN or sign in with gh"
                raise FeedError(f"GitHub answered {e.code} for {path}; {hint}")
            ANONYMOUS_REFUSED = True
        except OSError as e:
            raise FeedError(f"GitHub unreachable: {e}")
    return json.loads(run(["gh", "api", endpoint]))


def gh_list(path, params, keep_going, key=None):
    """Pages until a short one, or until keep_going(last item) says the window is behind us.

    key names the list inside an answer that wraps it, as the workflow runs do.
    """
    out = []
    for page in range(1, 200):
        answer = gh_page(path, {**params, "per_page": 100, "page": page})
        rows = answer.get(key) if key and isinstance(answer, dict) else answer
        if not isinstance(rows, list):
            raise FeedError(f"GitHub answered no list for {path}")
        out.extend(rows)
        if len(rows) < 100 or not keep_going(rows[-1]):
            return out
    raise FeedError(f"{path} paged past 200 pages; the window is wider than intended")


def who(account):
    """The login a public profile shows; never the name a commit was written under, which can be a person's own."""
    return (account or {}).get("login") or "unknown"


def ci_bucket(status):
    return CI_STATUS.get(status, "other")


def duration_s(r):
    a, b = parse_ts(r.get("run_started_at") or r.get("created_at")), parse_ts(r.get("updated_at"))
    return (b - a).total_seconds() if a and b else None


def tally(items, status_of, duration_of, flaky_keys):
    """items grouped into the counters ci-health.json prints for both totals and each workflow."""
    c = {"runs": len(items), "success": 0, "failure": 0, "cancelled": 0, "skipped": 0, "other": 0}
    durs = []
    for it in items:
        b = ci_bucket(status_of(it))
        c[b] += 1
        d = duration_of(it)
        # Only a finished success or failure measures how long work takes;
        # a cancelled or skipped run's span is how soon someone gave up.
        if d is not None and b in ("success", "failure"):
            durs.append(d)
    c["flaky"] = flaky_keys
    decided = c["success"] + c["failure"]
    c["success_rate"] = round(100 * c["success"] / decided, 1) if decided else 0.0
    c["avg_duration_s"] = round(sum(durs) / len(durs)) if durs else 0
    return c


def flaky_count(items, status_of, sha_of):
    # A commit that failed and later passed under the same name is flaky: the
    # code did not change, so the failure was not the code's.
    failed = {sha_of(i) for i in items if ci_bucket(status_of(i)) == "failure"}
    passed = {sha_of(i) for i in items if ci_bucket(status_of(i)) == "success"}
    return len(failed & passed)


def transform_ci(runs, now, days=WINDOW_DAYS):
    """Workflow runs of the window as ci-health.json prints them: totals, the last day, one row per workflow."""
    since = now - datetime.timedelta(days=days)
    day = now - datetime.timedelta(hours=24)
    runs = [r for r in runs if parse_ts(r["created_at"]) >= since]
    # A run still going has no conclusion yet, so it counts as other.
    status = lambda r: r.get("conclusion")
    # The same workflow failing and then passing on one commit is flaky; two
    # different workflows on that commit disagreeing is not.
    totals = tally(runs, status, duration_s, flaky_count(runs, status, lambda r: (r["name"], r["head_sha"])))
    last = [r for r in runs if parse_ts(r["created_at"]) >= day]
    decided = [r for r in last if ci_bucket(status(r)) in ("success", "failure")]
    ok = sum(1 for r in decided if ci_bucket(status(r)) == "success")
    totals_24h = {
        "runs": len(last),
        "success": ok,
        "failure": len(decided) - ok,
        "success_rate": round(100 * ok / len(decided), 1) if decided else 0.0,
    }
    by_name = {}
    for r in runs:
        by_name.setdefault(r["name"], []).append(r)
    workflows = []
    for name, group in by_name.items():
        row = tally(group, status, duration_s, flaky_count(group, status, lambda r: r["head_sha"]))
        workflows.append({"name": name, **row})
    workflows.sort(key=lambda w: (-w["runs"], w["name"]))
    failures = [r for r in runs if ci_bucket(status(r)) == "failure"]
    failures.sort(key=lambda r: r["updated_at"], reverse=True)
    recent = [
        {
            "name": r["name"],
            "branch": r.get("head_branch") or "unknown",
            "event": r.get("event") or "unknown",
            "url": r["html_url"],
            "finished_at": iso_z(parse_ts(r["updated_at"])),
        }
        for r in failures[:15]
    ]
    return {
        "generated_at": iso_z(now),
        "window": {"days": days, "since": since.strftime("%Y-%m-%d")},
        "totals": totals,
        "totals_24h": totals_24h,
        "workflows": workflows[:30],
        "recent_failures": recent,
    }


def build_ci_health():
    now = datetime.datetime.now(datetime.timezone.utc)
    since = now - datetime.timedelta(days=WINDOW_DAYS)
    runs = []
    # A query that filters on creation lists RUNS_CAP runs at most, so the
    # window is asked for a day at a time; a day past the cap is not written
    # as if it were whole.
    for n in range(WINDOW_DAYS + 1):
        day = (since + datetime.timedelta(days=n)).strftime("%Y-%m-%d")
        found = gh_list("actions/runs", {"created": day}, lambda last: True, key="workflow_runs")
        if len(found) >= RUNS_CAP:
            raise FeedError(f"{day} has more workflow runs than GitHub lists ({RUNS_CAP})")
        runs += found
    return transform_ci(runs, now)


def transform_activity(commits, merged, issues, now, days=WINDOW_DAYS):
    since = now - datetime.timedelta(days=days)
    board = {}
    for c in commits:
        board[who(c.get("author"))] = board.get(who(c.get("author")), 0) + 1
    leaderboard = [{"author": a, "commits": n} for a, n in sorted(board.items(), key=lambda kv: (-kv[1], kv[0]))]
    recent = [
        {
            "sha": c["sha"][:7],
            "author": who(c.get("author")),
            "message": c["commit"]["message"].split("\n", 1)[0],
            "url": c["html_url"],
            "date": iso_z(parse_ts(c["commit"]["committer"]["date"])),
        }
        for c in commits[:12]
    ]
    prs = [p for p in merged if p.get("merged_at") and parse_ts(p["merged_at"]) >= since]
    prs.sort(key=lambda p: p["merged_at"], reverse=True)
    opened = sum(1 for i in issues if parse_ts(i["created_at"]) >= since)
    closed = sum(1 for i in issues if i.get("closed_at") and parse_ts(i["closed_at"]) >= since)
    return {
        "generated_at": iso_z(now),
        "window": {"days": days, "since": iso_z(since)},
        "commits": {"total": len(commits), "authors": len(board), "leaderboard": leaderboard, "recent": recent},
        "pull_requests": {
            "merged": len(prs),
            "recent": [
                {"number": p["number"], "title": p["title"], "user": who(p.get("user")), "url": p["html_url"]}
                for p in prs[:10]
            ],
        },
        "issues": {"opened": opened, "closed": closed},
    }


def build_activity():
    now = datetime.datetime.now(datetime.timezone.utc)
    since = now - datetime.timedelta(days=WINDOW_DAYS)
    stamp = iso_z(since)
    commits = gh_list("commits", {"since": stamp}, lambda last: True)
    # Newest update first, so the listing can stop at the first one outside the window.
    closed = gh_list(
        "pulls", {"state": "closed", "sort": "updated", "direction": "desc"}, lambda last: parse_ts(last["updated_at"]) >= since
    )
    # The issues endpoint lists pull requests too.
    issues = [i for i in gh_list("issues", {"state": "all", "since": stamp}, lambda last: True) if "pull_request" not in i]
    return transform_activity(commits, closed, issues, now)


# --- kanban -----------------------------------------------------------------

# The column names are the GitHub project board's, kept because the page's
# charts, phases and home status are keyed by them.
KANBAN_COLUMNS = ["Theory", "AI", "Todo", "Backlog", "Error", "Support", "Staging", "Review", "Done"]
# Columns the workspace's status:: labels (tools/labels/labels.toml) land in.
KANBAN_STATUS = {"needs-review": "Review", "changes-requested": "Review", "approved": "Staging", "blocked": "Error"}
KANBAN_STATE = {"open": "OPEN", "closed": "CLOSED"}


def label_names(item):
    return [l["name"] if isinstance(l, dict) else l for l in item.get("labels") or []]


def kanban_column(item, is_pr):
    if item["state"] != "open":
        return "Done"
    labels = label_names(item)
    for label in labels:
        column = KANBAN_STATUS.get(label.removeprefix("status::")) if label.startswith("status::") else None
        if column:
            return column
    if is_pr:
        return "Review"
    if "type::bug" in labels:
        return "Error"
    return "Todo" if item.get("assignees") else "Backlog"


def kanban_item(item, is_pr):
    return {
        "type": "PULL_REQUEST" if is_pr else "ISSUE",
        "number": item["number"],
        "title": item["title"],
        "state": KANBAN_STATE.get(item["state"], item["state"].upper()),
        "url": item["html_url"],
        "assignees": [a["login"] for a in item.get("assignees") or []],
        "labels": label_names(item),
        "date": item["created_at"][:10],
        "closed": (item.get("closed_at") or "")[:10] or None,
        "milestone": (item.get("milestone") or {}).get("title"),
    }


def kanban_milestone(m, items):
    """A milestone as the roadmap and board show it; its counts are taken from
    the issue rows, so they add up with what the board lists."""
    mine = [i for i in items if i["milestone"] == m["title"]]
    return {
        "title": m["title"],
        "description": m.get("description") or "",
        "state": "CLOSED" if m["state"] == "closed" else "OPEN",
        # GitHub milestones have a due date and no start.
        "start": None,
        "due": (m.get("due_on") or "")[:10] or None,
        "url": m["html_url"],
        "open": sum(1 for i in mine if i["state"] == "OPEN"),
        "closed": sum(1 for i in mine if i["state"] == "CLOSED"),
    }


def transform_kanban(issues, prs, now, milestones=()):
    columns = {c: [] for c in KANBAN_COLUMNS}
    # Only open pull requests are listed: a merged one is history, and the
    # issue it serves is already on the board once it closes.
    # Every row is one anyone can read in this public tracker; nothing is
    # filtered, so anything that must not be published does not belong in an
    # issue of this repository.
    rows = [(i, False) for i in issues]
    rows += [(p, True) for p in prs if p["state"] == "open"]
    for item, is_pr in rows:
        columns[kanban_column(item, is_pr)].append(kanban_item(item, is_pr))
    for items in columns.values():
        items.sort(key=lambda i: (i["date"], i["number"]), reverse=True)
    every = [i for items in columns.values() for i in items if i["type"] == "ISSUE"]
    ordered = sorted(milestones, key=lambda m: ((m.get("due_on") or "9999")[:10], m["title"]))
    return {
        "generated_at": iso_z(now),
        "project": {"title": "KBVE", "url": f"{GITHUB_WEB}/{github_repo()}/issues", "total_items": len(rows)},
        "summary": {c: len(items) for c, items in columns.items()},
        "columns": columns,
        "milestones": [kanban_milestone(m, every) for m in ordered],
    }


def build_kanban():
    # The issues endpoint lists pull requests too; the open ones are asked for
    # on their own below.
    issues = [i for i in gh_list("issues", {"state": "all"}, lambda last: True) if "pull_request" not in i]
    if not issues:
        raise FeedError("GitHub listed no issue at all")
    prs = gh_list("pulls", {"state": "open"}, lambda last: True)
    milestones = gh_list("milestones", {"state": "all"}, lambda last: True)
    return transform_kanban(issues, prs, datetime.datetime.now(datetime.timezone.utc), milestones)


BUILDERS = {
    "deps": build_deps,
    "releases": build_releases,
    "security": build_security,
    "ci-health": build_ci_health,
    "activity": build_activity,
    "kanban": build_kanban,
    "platform": build_platform,
}


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("feed", nargs="+", choices=[*BUILDERS, "all"])
    ap.add_argument("--out", help="write here instead of the site's public/data/dashboard")
    args = ap.parse_args(argv)
    global OUT
    if args.out:
        OUT = Path(args.out)
    names = list(BUILDERS) if "all" in args.feed else list(dict.fromkeys(args.feed))
    # One feed's failure must not cost the others their week, but the run still
    # ends red.
    failed = []
    for n in names:
        try:
            write_feed(n, BUILDERS[n]())
        except Exception as e:  # noqa: BLE001 -- whatever one builder hits, the rest still run
            failed.append(n)
            print(f"dashboard-feeds: {n}: {type(e).__name__}: {e}", file=sys.stderr)
            continue
        print(f"dashboard-feeds: wrote {n}.json")
    if failed:
        print(f"dashboard-feeds: failed: {', '.join(failed)}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
