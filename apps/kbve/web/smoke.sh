#!/bin/sh
# usage: smoke.sh IMAGE
# The front page, a page from docs/ and the schema list are served; a missing page is a
# 404; the sitemap carries dates and kbve-cdn finds its list.
set -eu
id=$(docker run -d -p 127.0.0.1::8080 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 8080 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS --compressed -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/" || fail "no front page"
curl -fsS --compressed -o /dev/null "$at/application/git/" || fail "no page from docs/"
curl -fsS --compressed -o /dev/null "$at/api/proto.json" || fail "no schema list"
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/no-such-page/")" = 404 ] || fail "a missing page is not a 404"
curl -fsS --compressed "$at/sitemap-0.xml" | grep -q '<lastmod>' || fail "the sitemap has no dates"
curl -fsS "$at/_kbve/.release" | grep -q '\.js$' || fail "no list of bundles for kbve-cdn"
echo "pages and schemas served"
