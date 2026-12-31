"""Which projects a changed lockfile, or a file beside it, reaches.

moon answers this only where a task names the lockfile as an input: no node
task does, and a crate's own tasks name neither Cargo.lock nor the root
Cargo.toml. ALL stands for a change these files cannot place. A file that is
not understood raises, never reads as unchanged; the caller then checks it all.
"""

import posixpath
import re
import tomllib

ALL = None
PNPM_LOCK = "pnpm-lock.yaml"
PNPM_WORKSPACE = "pnpm-workspace.yaml"
# What pnpm copies into the lockfile, resolved.
LOCKED = {"catalog", "catalogs", "overrides", "packages"}
# The .prototools pins some check runs on.
TOOLS = {"deno", "node", "pnpm", "rust", "uv"}
RUNTIME = ("dependencies", "optionalDependencies")
KEY = r"('(?:[^']|'')*'|[^'\s].*?)"


def ends(graph, changed, wanted):
    """The nodes `wanted` accepts from which a changed node can be reached."""
    parents = {}
    for node, edges in graph.items():
        for edge in edges:
            parents.setdefault(edge, set()).add(node)
    seen, queue = set(changed), list(changed)
    while queue:
        for parent in parents.get(queue.pop(), ()):
            if parent not in seen:
                seen.add(parent)
                queue.append(parent)
    return {node for node in seen if wanted(node)}


def differs(old, new):
    return {k for k in old.keys() | new.keys() if old.get(k) != new.get(k)}


# ── pnpm ──


def sections(text):
    parts = re.split(r"(?m)^(\w+):", text)
    return dict(zip(parts[1::2], parts[2::2]))


def entries(text, indent):
    """The keys at one indent of a block pnpm wrote, each with the lines under it."""
    out, body = {}, None
    pad = " " * indent
    for line in text.splitlines():
        if line in ("", " {}"):
            continue
        if line.startswith(pad + " "):
            if body is None:
                raise ValueError(f"no key above {line!r}")
            body.append(line)
            continue
        found = re.fullmatch(pad + KEY + r":(?: (.*))?", line)
        if not found:
            raise ValueError(f"not understood: {line!r}")
        body = out[found[1].strip("'")] = [found[2] or ""]
    return {key: "\n".join(lines) for key, lines in out.items()}


def under(body, indent):
    return entries(body.partition("\n")[2], indent)


def pnpm_graph(text):
    """(what governs every install, {node: edges}, {package: its resolution})."""
    whole = text.split("\n---\n")
    top = sections(whole[-1])
    importers, packages, snapshots = (
        entries(top.pop(name), 2) for name in ("importers", "packages", "snapshots")
    )
    if not importers:
        raise ValueError("no importers")
    for resolved in ("catalogs", "overrides"):
        top.pop(resolved, None)

    def target(name, version, at):
        version = version.strip("'")
        if version.startswith("link:") and at is not None:
            return "runtime", posixpath.normpath(posixpath.join(at, version[5:]))
        for key in (f"{name}@{version}", version):
            if key in snapshots:
                return "package", key
        raise ValueError(f"{name} {version} is not in the lockfile")

    graph, made = {}, {}
    for at, body in importers.items():
        kinds = {
            kind: {
                target(name, entries(one.partition("\n")[2], 8)["version"], at)
                for name, one in under(deps, 6).items()
            }
            for kind, deps in under(body, 4).items()
            if kind.endswith("ependencies")
        }
        graph["importer", at] = set().union(*kinds.values())
        # Its devDependencies are its own: nothing built from it installs them.
        graph["runtime", at] = set().union(*(kinds.get(k, ()) for k in RUNTIME))
    for key, body in snapshots.items():
        node = "package", key
        kinds = under(body, 4)
        graph[node] = {
            target(name, version, None)
            for kind in RUNTIME
            for name, version in under(kinds.get(kind, ""), 6).items()
        }
        made[node] = under(packages[key.partition("(")[0]], 4)["resolution"]
    return (whole[:-1], top), graph, made


def pnpm_lock(old, new):
    """Directories of the importers whose installed packages changed, or ALL."""
    governs, graph, made = pnpm_graph(new)
    was_governed, was, was_made = pnpm_graph(old)
    if governs != was_governed:
        return ALL
    changed = {
        node
        for node, edges in graph.items()
        if was.get(node) != edges or was_made.get(node) != made.get(node)
    }
    reached = {at for _, at in ends(graph, changed, lambda n: n[0] == "importer")}
    # The root's packages are on every project's path.
    return ALL if "." in reached else reached


def pnpm_workspace(old, new, lock_changed):
    """What the lockfile's own answer leaves out."""

    def settings(text):
        lines = (re.sub(r"(^|\s)#.*", "", line).rstrip() for line in text.splitlines())
        lines = [line for line in lines if line]
        found = sections("\n".join(lines))
        for line in lines:
            if not re.match(r"\w+:|\s|- ", line):
                raise ValueError(f"not understood: {line!r}")
        for key in LOCKED & found.keys():
            if not re.match(r"\s*(\n|[\[{])", found[key]):
                raise ValueError(f"{key} is no table or list")
        if not found or not re.match(r"\w+:", lines[0]):
            raise ValueError("no settings")
        return found

    changed = differs(settings(old), settings(new)) - {"auditConfig"}
    if not changed or (lock_changed and changed <= LOCKED):
        return set()
    return ALL


# ── cargo ──


def cargo_graph(text):
    """{(name, version, source): edges} and each registry package's checksum. A
    member's version is left out: a release raises it and changes no code."""
    packages = tomllib.loads(text)["package"]
    if not packages:
        raise ValueError("no packages")

    def node(p):
        return p["name"], p["version"] if "source" in p else "", p.get("source", "")

    named = {}
    for p in packages:
        full = f"{p['name']} {p['version']}"
        names = [p["name"], full]
        if "source" in p:
            # A dependency line names a git source without the revision after `#`.
            names.append(f"{full} ({p['source'].partition('#')[0]})")
            names.append(f"{full} ({p['source']})")
        for name in names:
            named.setdefault(name, set()).add(node(p))
    graph = {
        node(p): set().union(*(named[d] for d in p.get("dependencies", ())))
        for p in packages
    }
    return graph, {node(p): p.get("checksum") for p in packages}


def cargo_lock(old, new, seeds=()):
    """Members whose dependencies changed, and those that build from `seeds`."""
    graph, sums = cargo_graph(new)
    was, was_sums = cargo_graph(old)
    changed = {
        node
        for node, edges in graph.items()
        if was.get(node) != edges or was_sums.get(node) != sums[node]
    } | {node for node in graph if not node[2] and node[0] in seeds}
    return {name for name, _, _ in ends(graph, changed, lambda n: not n[2])}


def cargo_root(old, new, grown=False):
    """Names whose [workspace.dependencies] line changed, or ALL. With `grown`, a
    member more is no change: it is in nothing that `cargo -p` builds of another."""

    def split(text):
        manifest = tomllib.loads(text)
        workspace = manifest.get("workspace", {})
        return workspace.pop("dependencies", {}), manifest

    was, was_rest = split(old)
    now, rest = split(new)
    if grown and set(was_rest["workspace"]["members"]) <= set(rest["workspace"]["members"]):
        was_rest["workspace"]["members"] = rest["workspace"]["members"]
    return differs(was, now) if rest == was_rest else ALL


def inherits(manifest, names):
    """Whether a crate takes one of these from [workspace.dependencies]."""
    return any(
        isinstance(spec, dict) and spec.get("workspace") and name in names
        for table in (manifest, *manifest.get("target", {}).values())
        for kind in ("dependencies", "dev-dependencies", "build-dependencies")
        for name, spec in table.get(kind, {}).items()
    )


def tools(old, new):
    """The tools whose .prototools pin changed."""
    was, now = tomllib.loads(old), tomllib.loads(new)
    for name in TOOLS:
        if not all(isinstance(pins.get(name, ""), str) for pins in (was, now)):
            raise ValueError(f"{name} is no version")
    return differs(was, now)
