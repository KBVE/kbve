#!/bin/sh
# alerts-test.sh <name> <manifest>: runs <name>-alerts.test.yaml against the PrometheusRule that ends the manifest,
# a path inside the kube tree (kube/, or KUBE_POLICY_DIR); without one this prints SKIP and passes.
# Needs promtool on PATH, or docker.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here/../.."
check="$1 alerts"
. "$here/kube-tree.sh"
manifest="$tree/$2"
[ -f "$manifest" ] || { echo "$check: $manifest does not exist" >&2; exit 1; }
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
command -v promtool >/dev/null || promtool() {
    docker run --rm --user "$(id -u)" -v "$dir:$dir:ro" --entrypoint promtool \
        quay.io/prometheus/prometheus:v3.15.1 "$@"
}
sed -e '1,/^kind: PrometheusRule/d' "$manifest" |
    sed -e '1,/^spec:/d' -e 's/^    //' >"$dir/rules.yaml"
cp "$here/$1-alerts.test.yaml" "$dir/"
promtool check rules "$dir/rules.yaml"
promtool test rules "$dir/$1-alerts.test.yaml"
