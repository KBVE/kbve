import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

COLOR_RE = re.compile(r"^#[0-9a-fA-F]{6}$")


def default_labels_path() -> Path:
    repo_rel = Path("tools/labels/labels.toml")
    return repo_rel if repo_rel.is_file() else Path(__file__).resolve().parent / "labels.toml"


def check_labels(path: Path) -> tuple[int, list[str]]:
    filename = path.name
    if not path.is_file():
        return 1, [f"{filename}: file not found at {path}"]

    try:
        with open(path, "rb") as f:
            data = tomllib.load(f)
    except Exception as e:
        return 1, [f"{filename}: invalid TOML: {e}"]

    raw_labels = data.get("label")
    if raw_labels is not None and not isinstance(raw_labels, list):
        return 1, [f"{filename}: 'label' must be an array of tables ([[label]])"]
    if not raw_labels:
        return 1, [f"{filename}: missing or empty [[label]] array"]

    errors, declared_names = [], []
    seen_names, replaces_map = set(), {}
    scope_colors: dict[str, tuple[str, str, str]] = {}

    for idx, item in enumerate(raw_labels, start=1):
        if not isinstance(item, dict):
            errors.append(f"{filename}: label #{idx} is not a table")
            continue

        name = item.get("name")
        if name is not None and not isinstance(name, str):
            errors.append(f"{filename}: label #{idx}: 'name' must be a string")
            continue
        if not name or not name.strip():
            errors.append(f"{filename}: label #{idx}: missing required field 'name'")
            continue
        name = name.strip()

        if name in seen_names:
            errors.append(f"{filename}: {name}: declared twice")
        else:
            seen_names.add(name)
            declared_names.append(name)

        color = item.get("color")
        if color is not None and not isinstance(color, str):
            errors.append(f"{filename}: {name}: 'color' must be a string")
        elif not color or not color.strip():
            errors.append(f"{filename}: {name}: missing required field 'color'")
        else:
            color = color.strip()
            if not COLOR_RE.match(color):
                errors.append(f"{filename}: {name}: color \"{color}\" is not #rrggbb")
            elif "::" in name:
                scope = name.split("::", 1)[0]
                if not scope:
                    errors.append(f"{filename}: {name}: missing scope prefix before '::'")
                else:
                    norm = color.lower()
                    if scope in scope_colors:
                        prev_norm, prev_color, prev_name = scope_colors[scope]
                        if norm != prev_norm:
                            errors.append(
                                f"{filename}: {name}: color \"{color}\" does not match scope '{scope}' color \"{prev_color}\" (from {prev_name})"
                            )
                    else:
                        scope_colors[scope] = (norm, color, name)

        desc = item.get("description")
        if desc is not None and not isinstance(desc, str):
            errors.append(f"{filename}: {name}: 'description' must be a string")
        elif not desc or not desc.strip():
            errors.append(f"{filename}: {name}: missing required field 'description'")
        elif len(desc) > 100:
            errors.append(f"{filename}: {name}: description is {len(desc)} characters, GitHub takes 100")

        replaces = item.get("replaces")
        if replaces is not None:
            if not isinstance(replaces, list):
                errors.append(f"{filename}: {name}: 'replaces' must be a list of strings")
            else:
                for rep in replaces:
                    if not isinstance(rep, str):
                        errors.append(f"{filename}: {name}: 'replaces' must be a list of strings")
                    elif not rep.strip():
                        errors.append(f"{filename}: {name}: 'replaces' entries must be non-empty strings")
                    elif rep in replaces_map:
                        errors.append(f"{filename}: {rep}: listed in replaces of both '{replaces_map[rep]}' and '{name}'")
                    else:
                        replaces_map[rep] = name

        for field in ("titles", "paths"):
            value = item.get(field)
            if value is not None and (
                not isinstance(value, list) or not all(isinstance(t, str) and t.strip() for t in value)
            ):
                errors.append(f"{filename}: {name}: '{field}' must be a list of non-empty strings")

    declared_set = set(declared_names)
    for rep, owner in replaces_map.items():
        if rep in declared_set:
            errors.append(f"{filename}: {rep}: both declared and in replaces of '{owner}'")

    for item in raw_labels:
        if isinstance(item, dict):
            target = item.get("superseded_by")
            if target is None:
                continue
            label = item.get("name") if isinstance(item.get("name"), str) else "?"
            if not isinstance(target, str):
                errors.append(f"{filename}: {label}: 'superseded_by' must be a string")
            elif target and target.strip() not in declared_set:
                errors.append(f"{filename}: {label}: superseded_by target '{target}' is not declared")

    if errors:
        return 1, errors

    scopes = {n.split("::", 1)[0] for n in declared_names if "::" in n}
    return 0, [f"{filename}: {len(declared_names)} labels, {len(scopes)} scopes, ok"]


def github_request(path: str, token: str, method: str = "GET", payload: dict | None = None) -> dict | list | None:
    data = json.dumps(payload).encode("utf-8") if payload is not None else None
    headers = {
        "Authorization": f"Bearer {token}",
        "Accept": "application/vnd.github+json",
        "X-GitHub-Api-Version": "2022-11-28",
        "User-Agent": "kbve-labels",
    }
    api = os.environ.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
    req = urllib.request.Request(f"{api}/{path}", data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            body = resp.read()
            return json.loads(body.decode("utf-8")) if body else None
    except urllib.error.HTTPError as e:
        sys.exit(f"error: GitHub API {method} {path}: HTTP {e.code}: {e.read().decode('utf-8', 'replace')}")
    except urllib.error.URLError as e:
        sys.exit(f"error: network error: {e.reason}")


def fetch_all(path: str, token: str) -> list[dict]:
    items, page = [], 1
    while True:
        sep = "&" if "?" in path else "?"
        data = github_request(f"{path}{sep}per_page=100&page={page}", token)
        if not isinstance(data, list):
            sys.exit("error: unexpected response from GitHub API: expected list")
        items.extend(data)
        if len(data) < 100:
            return items
        page += 1


def fetch_remote_labels(repo: str, token: str) -> list[dict]:
    return [
        {"name": l["name"], "color": f"#{l['color']}", "description": l.get("description") or ""}
        for l in fetch_all(f"repos/{repo}/labels", token)
    ]


def fetch_open_issues(repo: str, token: str) -> list[dict]:
    return [
        {"number": i["number"], "title": i["title"], "labels": [l["name"] for l in i["labels"]]}
        for i in fetch_all(f"repos/{repo}/issues?state=open", token)
        if "pull_request" not in i
    ]


def issue_problems(issues: list[dict], declared: list[dict]) -> list[str]:
    """Every open issue has an area:: label, and one whose title names a label's titles word has that label."""
    by_title = [(d["name"], [t.lower() for t in d["titles"]]) for d in declared if d.get("titles")]
    problems = []
    for issue in sorted(issues, key=lambda i: i["number"]):
        have = set(issue.get("labels") or [])
        title = (issue.get("title") or "").lower()
        ref = f"#{issue['number']} {issue.get('title', '')}"
        if not any(l.startswith("area::") for l in have):
            problems.append(f"{ref}: no area:: label")
        for name, words in by_title:
            if name not in have and any(re.search(rf"\b{re.escape(w)}\b", title) for w in words):
                problems.append(f"{ref}: title names {name.split('::', 1)[1]} but it lacks {name}")
    return problems


def compute_plan(declared: list[dict], remote: list[dict], prune: bool) -> list[dict]:
    remote_by_name = {r["name"]: r for r in remote}
    declared_by_name = {d["name"]: d for d in declared}
    actions, handled_remote, renamed = [], set(), set()

    for d in declared:
        dname = d["name"]
        if dname not in remote_by_name:
            for old in d.get("replaces", []):
                if old in remote_by_name:
                    rl = remote_by_name[old]
                    handled_remote.add(old)
                    renamed.add(dname)
                    actions.append({
                        "action": "rename",
                        "old_name": old,
                        "new_name": dname,
                        "color": d["color"],
                        "description": d["description"],
                    })
                    break

    for d in declared:
        dname = d["name"]
        if dname in remote_by_name:
            rl = remote_by_name[dname]
            handled_remote.add(dname)
            color_changed = (rl.get("color") or "").lower() != d["color"].lower()
            desc_changed = (rl.get("description") or "") != d["description"]
            if color_changed or desc_changed:
                actions.append({
                    "action": "update",
                    "name": dname,
                    "color": d["color"],
                    "description": d["description"],
                    "color_changed": color_changed,
                    "desc_changed": desc_changed,
                    "old_color": rl.get("color", ""),
                })
        elif dname not in renamed:
            actions.append({
                "action": "create",
                "name": dname,
                "color": d["color"],
                "description": d["description"],
            })

    for rl in remote:
        rname = rl["name"]
        if rname not in declared_by_name and rname not in handled_remote:
            actions.append({
                "action": "delete" if prune else "extra",
                "name": rname,
            })

    return actions


def print_plan(actions: list[dict]) -> None:
    if not actions:
        print("no changes needed")
        return

    for a in actions:
        act = a["action"]
        if act == "create":
            print(f"create: {a['name']} ({a['color']})")
        elif act == "rename":
            print(f"rename: {a['old_name']} -> {a['new_name']}")
        elif act == "update":
            details = []
            if a["color_changed"]:
                details.append(f"color {a['old_color']} -> {a['color']}")
            if a["desc_changed"]:
                details.append("description")
            print(f"update: {a['name']} ({', '.join(details)})")
        elif act == "delete":
            print(f"delete: {a['name']}")
        elif act == "extra":
            print(f"extra: {a['name']}")


def load_declared(args: argparse.Namespace) -> list[dict]:
    path = Path(args.file) if args.file else default_labels_path()
    code, messages = check_labels(path)
    if code != 0:
        sys.exit("\n".join(messages))
    with open(path, "rb") as f:
        return tomllib.load(f)["label"]


def github_token() -> str:
    token = (os.environ.get("GITHUB_TOKEN") or "").strip()
    return token or sys.exit("error: GITHUB_TOKEN environment variable is required")


def cmd_check(args: argparse.Namespace) -> int:
    path = Path(args.file) if args.file else default_labels_path()
    code, messages = check_labels(path)
    out = sys.stdout if code == 0 else sys.stderr
    for msg in messages:
        out.write(f"{msg}\n")
    return code


def cmd_plan(args: argparse.Namespace) -> int:
    actions = compute_plan(load_declared(args), fetch_remote_labels(args.repo, github_token()), args.prune)
    print_plan(actions)
    return 1 if args.exit_code and actions else 0


def cmd_apply(args: argparse.Namespace) -> int:
    token = github_token()
    actions = compute_plan(load_declared(args), fetch_remote_labels(args.repo, token), args.prune)
    print_plan(actions)
    base = f"repos/{args.repo}/labels"
    for a in actions:
        act = a["action"]
        if act == "extra":
            continue
        payload = None if act == "delete" else {"color": a["color"].lstrip("#"), "description": a["description"]}
        if act == "create":
            github_request(base, token, "POST", {"name": a["name"], **payload})
            continue
        old = a["old_name"] if act == "rename" else a["name"]
        if act == "rename":
            payload["new_name"] = a["new_name"]
        github_request(f"{base}/{urllib.parse.quote(old, safe='')}", token, "DELETE" if act == "delete" else "PATCH", payload)
    return 0


def areas_for(files: list[str], declared: list[dict]) -> list[str]:
    """The area:: of each file: the label with the longest path that starts it."""
    prefixes = [(p, d["name"]) for d in declared for p in d.get("paths", [])]
    found = set()
    for file in files:
        hits = [(len(p), name) for p, name in prefixes if (file.startswith(p) if p.endswith("/") else file == p)]
        if hits:
            found.add(max(hits)[1])
    return sorted(found)


def cmd_areas(args: argparse.Namespace) -> int:
    token = github_token()
    files = [f["filename"] for f in fetch_all(f"repos/{args.repo}/pulls/{args.pr}/files", token)]
    areas = areas_for(files, load_declared(args))
    # A sweep across the tree belongs to no one area.
    if not areas or len(areas) > 4:
        print(f"{len(areas)} areas in {len(files)} files, none set")
        return 0
    github_request(f"repos/{args.repo}/issues/{args.pr}/labels", token, "POST", {"labels": areas})
    print(f"set: {', '.join(areas)}")
    return 0


FORM_LABELS = re.compile(r"^labels:\s*(.+)$", re.MULTILINE)
BOT_LABELS = re.compile(r"^ +labels:\n((?: +- .+\n)+)", re.MULTILINE)


def config_labels(root: Path) -> list[tuple[Path, str]]:
    """Every label an issue template, Dependabot or Renovate puts on by itself."""
    found = []
    for path in sorted((root / ".github/ISSUE_TEMPLATE").glob("*.md")):
        for m in FORM_LABELS.finditer(path.read_text(encoding="utf-8")):
            found += [(path, l.strip(" '\"")) for l in m[1].strip("[] ").split(",")]
    path = root / ".github/dependabot.yml"
    if path.is_file():
        for m in BOT_LABELS.finditer(path.read_text(encoding="utf-8")):
            found += [(path, l.strip().removeprefix("- ").strip("'\"")) for l in m[1].splitlines()]
    path = root / "renovate.json"
    if path.is_file():
        config = json.loads(path.read_text(encoding="utf-8"))
        for rule in [config, config.get("vulnerabilityAlerts", {}), *config.get("packageRules", [])]:
            found += [(path, l) for l in rule.get("labels", []) + rule.get("addLabels", [])]
    return found


SOURCE_SUFFIXES = {".rs", ".py", ".ts", ".tsx", ".js", ".mjs", ".yml", ".yaml"}
LABEL_TOKEN_RE = re.compile(r"(?<![\w:])([a-z]+::[a-z0-9]+(?:-[a-z0-9]+)*)(?![\w:(<-])")


# A column named like a scope reads the same as a label in a Postgres cast.
SQL_CASTS = {"text", "int", "integer", "bigint", "uuid", "json", "jsonb", "numeric", "boolean", "date", "timestamptz", "varchar"}


def is_test_path(path: Path) -> bool:
    name = path.name
    return (
        "tests" in path.parts
        or name.startswith("test_")
        or ".test." in name
        or ".spec." in name
        or name.endswith("_test.py")
    )


SKIP_DIRS = {".git", "node_modules", "target", "dist", ".astro", ".moon", "__pycache__"}


def tracked_sources(root: Path) -> list[Path]:
    """Tracked files when git is at hand; a CI image without it walks its clean checkout."""
    try:
        out = subprocess.run(
            ["git", "ls-files", "-z"], cwd=root, capture_output=True, check=True
        ).stdout.decode()
        files = [Path(p) for p in out.split("\0") if p]
    except (OSError, subprocess.CalledProcessError):
        files = []
        for dirpath, dirnames, filenames in os.walk(root):
            dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
            files += [(Path(dirpath) / f).relative_to(root) for f in filenames]
    return [p for p in files if p.suffix in SOURCE_SUFFIXES]


def find_label_uses(root: Path, files: list[Path], scopes: set[str]) -> list[tuple[Path, int, str]]:
    """Scoped label literals in the given files, outside tests and this tool."""
    uses = []
    for rel in files:
        if is_test_path(rel) or rel.parts[:2] == ("tools", "labels"):
            continue
        try:
            text = (root / rel).read_text(encoding="utf-8")
        except (UnicodeDecodeError, OSError):
            continue
        for lineno, line in enumerate(text.splitlines(), 1):
            for m in LABEL_TOKEN_RE.finditer(line):
                scope, name = m.group(1).split("::")
                if scope in scopes and name not in SQL_CASTS:
                    uses.append((rel, lineno, m.group(1)))
    return uses


def check_uses(declared: list[dict], uses: list[tuple[Path, int, str]]) -> list[str]:
    by_name = {d["name"]: d for d in declared}
    errors = []
    for path, lineno, name in uses:
        d = by_name.get(name)
        if d is None:
            errors.append(f"{path}:{lineno}: {name} is not declared in labels.toml")
        elif d.get("superseded_by"):
            errors.append(f"{path}:{lineno}: {name} is superseded by {d['superseded_by']}")
    return errors


def cmd_uses(args: argparse.Namespace) -> int:
    declared = load_declared(args)
    names = {d["name"] for d in declared}
    scopes = {n.split("::")[0] for n in names if "::" in n}
    root = Path(args.root)
    uses = find_label_uses(root, tracked_sources(root), scopes)
    configs = config_labels(root)
    errors = check_uses(declared, uses)
    errors += [f"{p.relative_to(root)}: {l} is not declared in labels.toml" for p, l in configs if l not in names]
    for e in errors:
        print(e, file=sys.stderr)
    if not errors:
        print(f"{len(uses)} label uses in source and {len(configs)} in templates and bots, all declared")
    return 1 if errors else 0


def cmd_issues(args: argparse.Namespace) -> int:
    issues = fetch_open_issues(args.repo, github_token())
    problems = issue_problems(issues, load_declared(args))
    for p in problems:
        print(p, file=sys.stderr)
    if not problems:
        print(f"{len(issues)} open issues, all labelled by area")
    return 1 if problems else 0


def main() -> None:
    parser = argparse.ArgumentParser(description="Validate labels.toml and sync it to GitHub")
    subparsers = parser.add_subparsers(dest="command", required=True)

    def command(name: str, func, help: str, remote: bool = True) -> argparse.ArgumentParser:
        p = subparsers.add_parser(name, help=help)
        p.add_argument("--file", "-f", default=None, help="Path to labels.toml")
        if remote:
            p.add_argument("--repo", "-r", default=os.environ.get("GITHUB_REPOSITORY", "KBVE/kbve"))
        p.set_defaults(func=func)
        return p

    command("check", cmd_check, "Validate labels.toml offline", remote=False)
    uses = command("uses", cmd_uses, "Check labels named in source, templates and bots", remote=False)
    uses.add_argument("--root", default=".", help="Repository root")
    plan = command("plan", cmd_plan, "Print what apply would change")
    plan.add_argument("--prune", action="store_true", help="Count undeclared labels as deletions")
    plan.add_argument("--exit-code", action="store_true", help="Exit 1 when GitHub differs")
    apply = command("apply", cmd_apply, "Make GitHub match labels.toml")
    apply.add_argument("--prune", action="store_true", help="Delete undeclared labels")
    command("areas", cmd_areas, "Put area:: labels on a pull request by its files").add_argument("pr", type=int)
    command("issues", cmd_issues, "Name open issues without an area:: label")

    args = parser.parse_args()
    sys.exit(args.func(args))


if __name__ == "__main__":
    main()
