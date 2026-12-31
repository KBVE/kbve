#!/usr/bin/env python3
"""Fail when a copy of Cloudflare's address ranges differs from cloudflare-ranges.txt.

    cloudflare_ranges.py [--live]

--live also compares that file with what Cloudflare publishes. A range missing
from a copy refuses visitors; one too many lets others pass as Cloudflare.

The manifests in the kube tree (kube/, or KUBE_POLICY_DIR) are copies too. Without that
tree only the copies in code are compared, after a SKIP line. KUBE_POLICY_OPEN_HOSTS
names a file of the hostnames exempt from the limit, one per line.
"""
import http.client
import ipaddress
import os
import re
import subprocess
import sys
import time
import urllib.request
from collections import Counter
from pathlib import Path

import kube_tree
from shared_ip import read

LIST = Path(__file__).with_name("cloudflare-ranges.txt")
PUBLISHED = ("https://www.cloudflare.com/ips-v4", "https://www.cloudflare.com/ips-v6")
RUST = ("crates/jedi/src/auth/client_ip.rs", "crates/shieldwall/src/client_ip.rs")
TYPESCRIPT = "services/functions/deno/functions/_shared/ratelimit.ts"
KUBE = kube_tree.NAME
VISITOR = f"{KUBE}/supabase-gateway/manifests/visitor.yaml"
# Every file of this name must admit Cloudflare.
LIMIT = "cloudflare-only.yaml"
GATEWAY = "kbve-gateway"
OPEN_HOSTS = "KUBE_POLICY_OPEN_HOSTS"


def open_hosts():
    """Names exempt from the limit, one per line of the file OPEN_HOSTS names.

    Every other name there must be limited; a site whose limit is reverted belongs in
    the file until it is back. An explicit relative path stays inside the selected
    workspace. By default, use this checkout's open-hosts.txt when it exists.
    Without a file, two made-up names stand in.
    """
    path = os.environ.get(OPEN_HOSTS)
    selected = Path(path) if path else Path(__file__).with_name("open-hosts.txt")
    if not path and not selected.is_file():
        return {"direct.example.test", "game.example.test"}
    try:
        if kube_tree.EXTERNAL and path:
            selected = kube_tree.bounded(kube_tree.ROOT / selected)
        lines = selected.read_text().splitlines()
    except OSError as e:
        sys.exit(f"{OPEN_HOSTS}: cannot read {selected}: {e}")
    return {line.partition("#")[0].strip() for line in lines} - {""}


OPEN = open_hosts()


def networks(text):
    """One range per line; anything else is a ValueError."""
    return {ipaddress.ip_network(line) for line in text.split()}


def telling(want):
    """One of the ranges, as text or as Rust's hex, finds a copy this check does not know."""
    first = min(n for n in want if n.version == 4).network_address
    high, low = f"{int(first):08x}"[:4], f"{int(first):08x}"[4:]
    return rf"{re.escape(str(first))}/|0x{high}_?{low}"


def rows(text, table, row):
    """Every row of a table in code; one that is neither a row nor a comment is a ValueError."""
    found = re.search(table, text, re.S)
    if not found:
        raise ValueError(f"no table like {table}")
    body = re.sub(r"/\*.*?\*/|//[^\n]*", "", found[1], flags=re.S)
    if left := re.sub(row, "", body).replace(",", "").strip():
        raise ValueError(f"cannot read {left!r}")
    return re.findall(row, body)


def rust_ranges(text):
    row = r"\((0x[0-9a-fA-F_]+)(?: << (\d+))?, (\d+)\)"
    return {
        net((int(high, 16) << int(shift or 0), int(length)))
        for version, net in (("V4", ipaddress.IPv4Network), ("V6", ipaddress.IPv6Network))
        for high, shift, length in rows(text, rf"const CLOUDFLARE_{version}\b.*?= &\[(.*?)\];", row)
    }


def typescript_ranges(text):
    return {ipaddress.ip_network(s) for s in rows(text, r"const CLOUDFLARE\b.*?= \[(.*?)\];", r'"([^"]+)"')}


def range_lists(node, skip=lambda node: False):
    """Yield (ranges, other entries) for every list in a manifest that holds a range."""
    if skip(node):
        return
    if isinstance(node, dict):
        for value in node.values():
            yield from range_lists(value, skip)
    elif isinstance(node, list):
        found, bad = set(), []
        for entry in node:
            try:
                found.add(ipaddress.ip_network(entry if isinstance(entry, str) else ""))
            except ValueError:
                bad.append(entry)
        if found:
            yield found, bad
        for value in node:
            yield from range_lists(value, skip)


def difference(where, have, want):
    out = []
    for label, nets in (("lacks", want - have), ("has, and Cloudflare does not,", have - want)):
        if nets:
            out.append(f"{where}: {label} {', '.join(sorted(map(str, nets)))}")
    return out


def open_rules(doc, want):
    """What else a policy that admits Cloudflare lets in."""
    authorization = (doc.get("spec") or {}).get("authorization") or {}
    cloudflare = set(map(str, want))
    if authorization.get("defaultAction", "Deny") != "Deny":
        yield "admits everybody by default"
    for rule in authorization.get("rules") or []:
        ranges = (rule.get("principal") or {}).get("clientCIDRs") or []
        if rule.get("action") == "Allow" and cloudflare.isdisjoint(ranges):
            yield f"rule {rule.get('name', '?')} admits others than Cloudflare"


def is_ban(node):
    return isinstance(node, dict) and node.get("action") == "Deny" and "principal" in node


def unwrapped(docs):
    for path, doc in docs:
        if isinstance(doc, dict) and doc.get("kind") == "List":
            yield from unwrapped((path, item) for item in doc.get("items") or [])
        else:
            yield path, doc


def manifest_problems(docs, want, copies=None, admits=None):
    """docs: iterable of (path, doc). A list naming any Cloudflare range is a copy and must hold all of them.

    A policy's Deny rule may ban any of them. copies counts, by path, the entries telling() finds;
    admits collects the paths whose lists let Cloudflare in.
    """
    out = []
    tell = telling(want)
    for path, doc in unwrapped(docs):
        if not isinstance(doc, dict):
            continue
        where = f"{path}: {doc.get('kind')}/{(doc.get('metadata') or {}).get('name', '?')}"
        policy = doc.get("kind") == "SecurityPolicy"
        if copies is not None:
            entries = [str(e) for have, bad in range_lists(doc) for e in (*have, *bad) if not isinstance(e, dict)]
            copies[Path(path).as_posix()] += sum(bool(re.search(tell, e, re.I)) for e in entries)
        seen = False
        for have, bad in range_lists(doc, is_ban) if policy else range_lists(doc):
            if not have & want:
                continue
            seen = True
            out += [f"{where}: {entry!r} is no valid range" for entry in bad]
            # A policy that admits our own addresses admits what a second node forwards.
            if not policy:
                have = {n for n in have if n in want or not n.is_private}
            out += difference(where, have, want)
        if seen and policy:
            out += [f"{where}: {said}" for said in open_rules(doc, want)]
        if seen and admits is not None:
            admits.add(Path(path).as_posix())
    return out


def route_problems(docs):
    """Every name on the gateway is limited or in OPEN, and every limit names a route and is deployed."""
    routes, limits, resources, out = [], {}, {}, []
    for path, doc in unwrapped(docs):
        if not isinstance(doc, dict) or "parked" in path.parts:
            continue
        meta, spec = doc.get("metadata") or {}, doc.get("spec") or {}
        if path.name == "kustomization.yaml":
            resources[path.parent] = doc.get("resources") or []
        elif doc.get("kind") == "HTTPRoute":
            routes.append((path, meta.get("namespace"), meta.get("name"), spec))
        elif doc.get("kind") == "SecurityPolicy" and path.name == LIMIT:
            for ref in spec.get("targetRefs") or []:
                # With a sectionName it covers one rule of the route, not the site.
                if ref.get("kind") == "HTTPRoute" and not ref.get("sectionName"):
                    limits[meta.get("namespace"), ref.get("name")] = path
    # A route in a kustomize base has no namespace of its own.
    named = {(ns, name) for _, ns, name, _ in routes}
    for (ns, name), path in limits.items():
        if (ns, name) not in named and (None, name) not in named:
            out.append(f"{path}: limits {ns}/{name}, and there is no such HTTPRoute")
    for path in set(limits.values()):
        if path.parent in resources and path.name not in resources[path.parent]:
            out.append(f"{path}: not in the kustomization beside it, so never deployed")
    for path, ns, name, spec in routes:
        if not any(ref.get("name") == GATEWAY for ref in spec.get("parentRefs") or []):
            continue
        limited = (ns, name) in limits or ns is None and any(name == n for _, n in limits)
        for host in spec.get("hostnames") or ["every name"]:
            if limited and host in OPEN:
                out.append(f"{path}: {host} is reached without Cloudflare, and {name} is limited to it")
            elif not limited and host not in OPEN:
                out.append(f"{path}: {host} answers without Cloudflare; name {name} in a {LIMIT}, or list the host in the file {OPEN_HOSTS} names")
    return sorted(out)


def mentions(root, tell):
    """How many lines of each file name the telling range, prose aside."""
    found = subprocess.run(
        ["git", "grep", "--untracked", "-IciE", tell, "--", ".", ":!*.md", ":!*.mdx", ":!tools/kube-policy/test_cloudflare_ranges.py"],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )
    if found.returncode:
        raise RuntimeError(f"cannot search the tree for copies: {found.stderr.strip() or 'none found'}")
    return {path: int(n) for path, _, n in (line.rpartition(":") for line in found.stdout.splitlines())}


def workspace_mentions(root, tree, tell):
    found = {}
    for path in sorted(tree.rglob("*")):
        if not path.is_file() or path.suffix in (".md", ".mdx"):
            continue
        text = path.read_bytes()
        if b"\0" in text:
            continue
        count = sum(bool(re.search(tell, line, re.I)) for line in text.decode(errors="replace").splitlines())
        if count:
            found[path.relative_to(root).as_posix()] = count
    return found


def unknown_copies(found, copies):
    return [
        f"{path}: names Cloudflare's ranges where this check cannot read them; use a plain list, or teach it the file"
        for path, n in sorted(found.items())
        if n != copies.get(path, 0)
    ]


def repo_problems(root, want):
    errors = []
    copies = Counter({LIST.relative_to(LIST.parents[2]).as_posix(): 1})
    out = []
    manifest_root = kube_tree.ROOT if kube_tree.EXTERNAL else root
    tree = kube_tree.bounded(manifest_root / KUBE)
    manifest_copies = Counter() if kube_tree.EXTERNAL else copies
    if tree.is_dir():
        docs = [(path.relative_to(manifest_root), doc) for path, doc in read(tree, errors)]
        admits = set()
        out = manifest_problems(docs, want, manifest_copies, admits)
        limits = {p.relative_to(manifest_root).as_posix() for p in tree.rglob(LIMIT)}
        out += [f"{path}: admits no Cloudflare range; it must hold them all" for path in sorted((limits | {VISITOR}) - admits)]
        out += route_problems(docs)
        if kube_tree.EXTERNAL:
            try:
                out += unknown_copies(workspace_mentions(manifest_root, tree, telling(want)), manifest_copies)
            except OSError as e:
                errors.append(str(e))
    for path, parse in [(p, rust_ranges) for p in RUST] + [(TYPESCRIPT, typescript_ranges)]:
        copies[path] += 1
        try:
            out += difference(path, parse((root / path).read_text()), want)
        except (OSError, ValueError) as e:
            errors.append(f"{path}: cannot read its ranges: {e}")
    try:
        out += unknown_copies(mentions(root, telling(want)), copies)
    except RuntimeError as e:
        errors.append(str(e))
    return errors + out


def fetch(url, tries=3):
    request = urllib.request.Request(url, headers={"User-Agent": "cloudflare-ranges-check"})
    for left in reversed(range(tries)):
        try:
            with urllib.request.urlopen(request, timeout=15) as response:
                found = networks(response.read().decode())
            if not found:
                raise ValueError("empty answer")
            return found
        except (OSError, ValueError, http.client.HTTPException) as e:
            if not left:
                raise RuntimeError(f"{url}: no list of ranges after {tries} tries: {e}") from e
            time.sleep(5)


def published():
    v4, v6 = map(fetch, PUBLISHED)
    if not v4 or not v6:
        raise RuntimeError("Cloudflare published an empty list")
    return v4 | v6


def main(argv):
    if argv not in ([], ["--live"]):
        sys.exit(__doc__)
    want = networks(LIST.read_text())
    tree = kube_tree.path()
    if not tree.is_dir() and kube_tree.skip("cloudflare_ranges (manifests in the kube tree)", tree):
        return 1
    found = repo_problems(Path("."), want)
    if argv:
        try:
            changed = difference(LIST.name, want, published())
        except RuntimeError as e:
            found.append(str(e))
        else:
            if changed:
                changed.append(f"Cloudflare changed its ranges: update {LIST.name}, then run this without --live for each copy to change")
            found += changed
    for p in found:
        print(p, file=sys.stderr)
    if not found:
        agree = "every copy agrees" if tree.is_dir() else "every copy in code agrees"
        print(f"{len(want)} ranges, {agree}" + (", as Cloudflare publishes them" if argv else ""))
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
