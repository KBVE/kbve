#!/bin/sh
set -eu

KEYS=${KBVE_WG_DIR:-$HOME/.config/kbve/wg}
SHARE_PORT=${SHARE_PORT:-4433}
SITE_PORT=${SITE_PORT:-4324}

if [ ! -r "$KEYS/tls.crt" ] || [ ! -r "$KEYS/tls.key" ]; then
    echo "share: no certificate in $KEYS; run 'moon run wg:cert' first" >&2
    exit 1
fi

NAME=${WG_NAME:-}
if [ -z "$NAME" ]; then
    for key in "$KEYS"/*.key; do
        case $(basename "$key") in tls.key | *.new) continue ;; esac
        [ -e "$key" ] && NAME=$(basename "$key" .key)
    done
fi
if [ -z "$NAME" ]; then
    echo "share: cannot tell this machine's name; set WG_NAME" >&2
    exit 1
fi

STATIC_DIR=apps/rareicon/web/astro/dist \
STATIC_PRECOMPRESSED=false \
HTTP_HOST=127.0.0.1 \
HTTP_PORT=$SITE_PORT \
    cargo run -q -p rareicon-web &
SITE=$!
trap 'kill "$SITE" 2>/dev/null' EXIT INT TERM

echo "share: open https://$NAME.wg.kbve.com:$SHARE_PORT/play on the other device"
SHARE_PORT=$SHARE_PORT SITE_PORT=$SITE_PORT node apps/rareicon/web/share.mjs
