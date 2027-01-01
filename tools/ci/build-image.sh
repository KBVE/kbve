#!/bin/sh
# usage: build-image.sh FOLDER CONTEXT TAG. Builds FOLDER/Dockerfile and runs its smoke.sh.
set -eu
# The version a program reports comes from its Cargo.toml or package.json, which a
# release leaves alone. Only in CI, because it edits the checkout.
if [ "${CI:-}" = true ]; then
    for app in $(sh tools/version-sync/sync.sh apps "$1/version.toml"); do
        sh tools/version-sync/sync.sh stamp "$app"
    done
fi
sh tools/ci/sitemap-dates.sh "$1"
docker build -f "$1/Dockerfile" -t "$3" "$2"
if [ -f "$1/smoke.sh" ]; then
    sh "$1/smoke.sh" "$3"
else
    echo "$1 has no smoke.sh, so nothing ran the image"
fi
