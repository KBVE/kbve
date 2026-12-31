#!/bin/sh
# Runs alerts.test.yaml against the generated rule. Needs promtool on PATH, or docker.
# The rule is fixtures/backup-target-alerts.yaml, which `backup alerts` prints for the sample
# rows; a deployment points BACKUP_ALERTS_FILE at the rule it applies, built from its own rows.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
alerts=${BACKUP_ALERTS_FILE:-$here/fixtures/backup-target-alerts.yaml}
test -s "$alerts" || { echo "no generated alert rule at $alerts" >&2; exit 1; }
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
command -v promtool >/dev/null || promtool() {
    docker run --rm --user "$(id -u)" -v "$dir:$dir:ro" --entrypoint promtool \
        quay.io/prometheus/prometheus:v3.15.1 "$@"
}
sed -e '1,/^spec:/d' -e 's/^    //' "$alerts" >"$dir/rules.yaml"
cp "$here/alerts.test.yaml" "$dir/"
promtool check rules "$dir/rules.yaml"
promtool test rules "$dir/alerts.test.yaml"
