#!/bin/sh
# Copies the current wildcard certificate for the inventory's zone (*.<zone>)
# from the cluster onto this machine, for anything that serves on the network.
# Needs cluster credentials; a machine without them can still open what the
# others serve.
#
#   moon run wg:cert
set -eu

KEYS=${KBVE_WG_DIR:-$HOME/.config/kbve/wg}
SECRET=wg-wildcard-tls

mkdir -p "$KEYS"
umask 077
for part in crt key; do
    kubectl -n wg get secret "$SECRET" -o "jsonpath={.data.tls\.$part}" |
        openssl base64 -d -A >"$KEYS/tls.$part.new"
    if [ ! -s "$KEYS/tls.$part.new" ]; then
        echo "wg: $SECRET has no tls.$part yet; is the Certificate ready?" >&2
        exit 1
    fi
done
mv "$KEYS/tls.crt.new" "$KEYS/tls.crt"
mv "$KEYS/tls.key.new" "$KEYS/tls.key"

openssl x509 -in "$KEYS/tls.crt" -noout -subject -enddate
if ! openssl x509 -in "$KEYS/tls.crt" -noout -checkend $((14 * 24 * 3600)) >/dev/null; then
    echo "wg: expires within 14 days; cert-manager should have renewed it" >&2
fi
