#!/bin/sh
set -eu
id=$(docker run -d -p 127.0.0.1::4321 "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 4321 | head -1)"
fail() { echo "$1"; docker logs "$id"; exit 1; }
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || fail "no health"
curl -fsS "$at/" | grep -q '<title>SupportDate:' || fail "no front page"
curl -fsS "$at/arcade/" | grep -q '<title>Arcade:' || fail "no arcade"
curl -fsS "$at/blog/" | grep -q '<title>Blog | SupportDate' || fail "no blog"
curl -fsS "$at/blog/play-first/" | grep -q '<title>Play first, date later' || fail "no blog post"
curl -fsS "$at/horoscope/" | grep -q '<title>Daily horoscope' || fail "no horoscope"
echo "health ok, site served"
