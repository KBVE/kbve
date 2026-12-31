#!/bin/sh
# kubectl and talosctl must match the cluster wherever they run, not only inside
# this repo, so their pins are carried to proto's global config. The plugins
# point at the main checkout rather than a copy, which went stale once.
set -eu

root=$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")

for tool in kubectl talosctl; do
    version=$(sed -n "s/^$tool = \"\([0-9.]*\)\"/\1/p" .prototools)
    plugin=$(awk -v t="[tools.$tool]" '$0 == t { f = 1; next } /^\[/ { f = 0 } f && /^plugin/ { print }' .prototools |
        sed 's#.*"file://\./\(.*\)"#\1#')
    [ -n "$version" ] && [ -f "$root/$plugin" ] || { echo "no pin or plugin for $tool" >&2; exit 1; }
    proto plugin add --to global "$tool" "file://$root/$plugin"
    proto pin --to global "$tool" "$version"
    proto install "$tool" "$version"
done
