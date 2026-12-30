#!/bin/sh
# One rebuild: clone main, graph it, and point `current` at the result. The
# server only ever follows the symlink, so it never sees a half-written build.
set -eu

data=${GRAPH_DATA:-/data}
repo=/tmp/repo
mkdir -p "$HOME" "$data/builds"

# The token rides in a header for this one command, so it is never written
# into the clone's config or echoed in a URL.
auth=""
if [ -n "${GRAPH_TOKEN:-}" ]; then
    auth="http.extraHeader=Authorization: Basic $(printf '%s:%s' "${GRAPH_USER:-oauth2}" "$GRAPH_TOKEN" | base64 -w0)"
fi

rm -rf "$repo"
git ${auth:+-c "$auth"} clone --quiet --depth 1 --branch "${GRAPH_REF:-main}" \
    "${GRAPH_REPO:-https://github.com/KBVE/kbve.git}" "$repo"
sha=$(git -C "$repo" rev-parse HEAD)

if [ "$(readlink "$data/current" 2>/dev/null || true)" = "builds/$sha" ]; then
    echo "graph already built at $sha"
    exit 0
fi

kbve-graph --repo "$repo" --out "$data/builds/$sha" --prev "$data/current/report.json"
ln -sfn "builds/$sha" "$data/current.next"
mv -T "$data/current.next" "$data/current"

# The previous build stays for one cycle; anything older goes.
ls -1t "$data/builds" | tail -n +3 | while read -r old; do rm -rf "${data:?}/builds/$old"; done
rm -rf "$repo"
