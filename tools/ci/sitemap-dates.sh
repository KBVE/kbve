#!/bin/sh
# usage: sitemap-dates.sh FOLDER. Writes the dates of a site's pages beside the source,
# as its image is built without .git. version.toml's `sitemap` names the page folders.
set -eu
paths=$(sed -n 's/^sitemap = "\(.*\)"$/\1/p' "$1/version.toml")
[ -n "$paths" ] || exit 0
# shellcheck disable=SC2086
sh packages/astro/sitemap/lastmod-export.sh .sitemap-lastmod.json $paths
