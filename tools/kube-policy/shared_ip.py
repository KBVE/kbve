#!/usr/bin/env python3
"""Fail when LoadBalancers sharing a Cilium IP do not all state the same externalTrafficPolicy.

    shared_ip.py [ROOT]

Reads raw manifests under ROOT (default kube/, or KUBE_POLICY_DIR): Services, and the
envoyService of Envoy Gateway EnvoyProxy objects, whose default policy is Local, not Cluster.
"""
import sys
from pathlib import Path

import yaml

import kube_tree

SHARING_KEY = "lbipam.cilium.io/sharing-key"


def load_balancers(doc):
    """Yield (name, annotations, policy) for each LoadBalancer the document makes."""
    if not isinstance(doc, dict):
        return
    kind = doc.get("kind")
    name = f"{kind}/{(doc.get('metadata') or {}).get('namespace', '?')}/{(doc.get('metadata') or {}).get('name', '?')}"
    if kind == "Service":
        spec = doc.get("spec") or {}
        if spec.get("type") == "LoadBalancer":
            meta = doc.get("metadata") or {}
            yield name, meta.get("annotations") or {}, spec.get("externalTrafficPolicy")
    elif kind == "EnvoyProxy":
        svc = (((doc.get("spec") or {}).get("provider") or {}).get("kubernetes") or {}).get("envoyService") or {}
        if svc.get("type") == "LoadBalancer":
            yield name, svc.get("annotations") or {}, svc.get("externalTrafficPolicy")


def problems(docs):
    """docs: iterable of (path, doc). Returns a list of messages, empty when every sharing group agrees."""
    groups = {}
    out = []
    for path, doc in docs:
        for name, annotations, policy in load_balancers(doc):
            key = annotations.get(SHARING_KEY)
            if key is None:
                continue
            if policy is None:
                out.append(f"{path}: {name} shares {key} without stating externalTrafficPolicy")
                continue
            groups.setdefault(key, {}).setdefault(policy, []).append(name)
    for key, by_policy in sorted(groups.items()):
        if len(by_policy) > 1:
            detail = "; ".join(f"{p}: {', '.join(sorted(n))}" for p, n in sorted(by_policy.items()))
            out.append(f"sharing-key {key} mixes externalTrafficPolicy ({detail})")
    return out


def read(root, errors):
    """Yield (path, doc) for every manifest under root; a file that does not parse goes to errors."""
    for path in sorted(Path(root).rglob("*.y*ml")):
        try:
            docs = list(yaml.safe_load_all(path.read_text()))
        except yaml.YAMLError as e:
            errors.append(f"{path}: does not parse, so it goes unchecked: {e}".replace("\n", " "))
            continue
        for doc in docs:
            yield path, doc


def main():
    asked = len(sys.argv) > 1
    root = kube_tree.path(sys.argv[1] if asked else kube_tree.NAME)
    if not root.is_dir():
        return kube_tree.skip("shared_ip", root, asked)
    errors = []
    found = problems(read(root, errors))
    found[:0] = errors
    for p in found:
        print(p, file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
