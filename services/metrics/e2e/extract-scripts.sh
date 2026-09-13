#!/usr/bin/env bash
# Lift the production shell scripts out of their ConfigMaps, byte for byte.
#
# The alternative is a second copy of each script kept in this directory, which
# is the arrangement that produced the bug this harness now covers: the e2e
# schema said one thing, the cluster ran another, and both were "generated from
# the same source". Reading the manifest itself means there is nothing to drift.
set -euo pipefail

root=$(cd "$(dirname "$0")/../../.." && pwd)
out="$(dirname "$0")/.generated"
mkdir -p "$out"

# A ConfigMap data key introducing a literal block scalar, 8-space indented.
block() {
    awk -v key="$2" '
        $0 ~ "^    " key ": \\|$" { grab = 1; next }
        grab && $0 !~ /^        / && $0 != "" { exit }
        grab { sub(/^        /, ""); print }
    ' "$1"
}

extract() {
    block "$root/$1" "$2" > "$out/$2"
    [ -s "$out/$2" ] || { echo "extract: $2 came back empty from $1" >&2; exit 1; }
    head -1 "$out/$2" | grep -q '^#!/bin/sh' \
        || { echo "extract: $2 does not start with a shebang -- block scalar parse is wrong" >&2; exit 1; }
    chmod +x "$out/$2"
    echo "  $2  <- $1  ($(wc -l < "$out/$2" | tr -d ' ') lines)"
}

echo "==> Extracting production scripts from their manifests"
extract apps/kube/metrics/manifest/telemetry-ch-setup-job.yaml setup.sh
extract apps/kube/clickhouse/manifests/ch-ingest-grants-job.yaml grants.sh
