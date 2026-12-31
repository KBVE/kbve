#!/bin/sh
# Snapshot of the cluster's server version and API versions for render.py.
set -eu
out="$(dirname "$0")/api-versions.txt"
{
    kubectl version -o json | python3 -c 'import json,sys; print(json.load(sys.stdin)["serverVersion"]["gitVersion"])'
    kubectl api-versions
} > "$out"
echo "wrote $(wc -l < "$out") lines to $out"
