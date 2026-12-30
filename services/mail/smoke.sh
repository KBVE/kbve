#!/bin/sh
# usage: smoke.sh IMAGE
# It answers with nothing behind it, and no mailbox opens without a session.
set -eu
id=$(docker run -d -p 127.0.0.1::5600 -e MAIL_ALLOWED_ORIGINS=https://smoke.example "$1")
trap 'docker rm -f "$id" >/dev/null' EXIT
at="http://$(docker port "$id" 5600 | head -1)"
curl -fsS -o /dev/null --retry 30 --retry-delay 1 --retry-all-errors "$at/health" || { docker logs "$id"; exit 1; }
[ "$(curl -s -o /dev/null -w '%{http_code}' "$at/mail/inbox")" = 401 ] || { docker logs "$id"; exit 1; }
echo "health ok, no session is refused"
