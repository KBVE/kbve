#!/usr/bin/env python3
"""Fail when an Envoy Gateway proxy could log a query string or a credential header.

    gateway_log.py [ROOT]

Reads raw manifests under ROOT (default kube/, or KUBE_POLICY_DIR). Envoy Gateway's own
default format logs the full path, so every EnvoyProxy states a format or merges over
its class's.
"""
import re
import sys
from pathlib import Path

import kube_tree
from shared_ip import read

CONTROLLER = "gateway.envoyproxy.io/gatewayclass-controller"
OPERATOR = re.compile(r"%([A-Z0-9_]+)(?:\(([^()%]*)\))?(?::\d+)?%")
# Request headers a format may name whole; any other goes in REQ_WITHOUT_QUERY or stays out.
HEADERS = {":METHOD", ":AUTHORITY", "USER-AGENT", "X-FORWARDED-FOR", "X-REQUEST-ID"}
PATH_HEADERS = {":PATH", "X-ENVOY-ORIGINAL-PATH", "REFERER"}
PLAIN = {
    "BYTES_RECEIVED",
    "BYTES_SENT",
    "CONNECTION_TERMINATION_DETAILS",
    "DOWNSTREAM_LOCAL_ADDRESS",
    "DOWNSTREAM_REMOTE_ADDRESS",
    "DURATION",
    "PROTOCOL",
    "REQUESTED_SERVER_NAME",
    "RESPONSE_CODE",
    "RESPONSE_CODE_DETAILS",
    "RESPONSE_FLAGS",
    "ROUTE_NAME",
    "START_TIME",
    "UPSTREAM_CLUSTER",
    "UPSTREAM_HOST",
    "UPSTREAM_LOCAL_ADDRESS",
    "UPSTREAM_TRANSPORT_FAILURE_REASON",
}


def unsafe(value):
    """The operators in one format string that are not known to be safe to store."""
    out = []
    for m in OPERATOR.finditer(value):
        op, arg = m.group(1), m.group(2)
        named = {h.strip().upper() for h in (arg or "").split("?")}
        safe = (
            (op in PLAIN and (arg is None or op == "START_TIME"))
            or (op == "REQ" and named <= HEADERS)
            or (op == "REQ_WITHOUT_QUERY" and named <= HEADERS | PATH_HEADERS)
            or (op == "RESP" and named == {"X-ENVOY-UPSTREAM-SERVICE-TIME"})
        )
        if not safe:
            out.append(m.group(0))
    if "%" in OPERATOR.sub("", value):
        out.append(value)
    return out


def log_problems(log):
    """Problems with one accessLog that is stated and not disabled."""
    out = []
    settings = log.get("settings") or []
    if not settings:
        out.append("states no accessLog settings, so the default format logs the query string")
    for setting in settings:
        fmt = setting.get("format") or {}
        values = [str(v) for v in (fmt.get("json") or {}).values()]
        if fmt.get("text"):
            values.append(fmt["text"])
        if not values:
            out.append("has a setting with no format, so the default format logs the query string")
        for value in values:
            out += [f"logs {op}, which is not on the safe list" for op in unsafe(value)]
        if any(s.get("type") == "ALS" for s in setting.get("sinks") or []):
            out.append("has an ALS sink, which ignores the format and sends the full path")
    return out


def problems(docs):
    """docs: iterable of (path, doc). Returns a list of messages, empty when no proxy logs a query string."""
    proxies, classes, out = {}, [], []
    for path, doc in docs:
        if not isinstance(doc, dict):
            continue
        meta, spec = doc.get("metadata") or {}, doc.get("spec") or {}
        if doc.get("kind") == "EnvoyProxy":
            proxies[f"{path}: EnvoyProxy/{meta.get('name')}"] = (meta.get("name"), spec)
        elif doc.get("kind") == "GatewayClass" and spec.get("controllerName") == CONTROLLER:
            classes.append((f"{path}: GatewayClass/{meta.get('name')}", (spec.get("parametersRef") or {}).get("name")))

    if not classes:
        out.append("no Envoy Gateway GatewayClass found, so nothing states the access log format")
    for label, ref in classes:
        if ref not in {name for name, _ in proxies.values()}:
            out.append(f"{label} names no EnvoyProxy, so its Gateways log the default format")
    bases = {ref for _, ref in classes}
    for label, (name, spec) in proxies.items():
        log = (spec.get("telemetry") or {}).get("accessLog")
        if log is None and name not in bases:
            if spec.get("mergeType") not in ("StrategicMerge", "JSONMerge"):
                out.append(f"{label} replaces its class's access log format; set mergeType")
        elif not (log or {}).get("disable"):
            out += [f"{label} {p}" for p in log_problems(log or {})]
    return out


def main():
    asked = len(sys.argv) > 1
    root = kube_tree.path(sys.argv[1] if asked else kube_tree.NAME)
    if not root.is_dir():
        return kube_tree.skip("gateway_log", root, asked)
    errors = []
    found = problems(read(root, errors))
    found[:0] = errors
    for p in found:
        print(p, file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
