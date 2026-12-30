#!/bin/sh
# Parses bootstrap.sh and the join.sh that cloud-init carries, and renders the template.
set -eu
cd "$(dirname "$0")"

sh -n bootstrap.sh

rendered=$(mktemp)
join=$(mktemp)
trap 'rm -f "$rendered" "$join"' EXIT

sh bootstrap.sh render --name n --wg-private-key k --wg-address 192.0.2.2/32 \
    --wg-peer-pubkey p --wg-endpoint h:1 --wg-allowed-ips 192.0.2.0/24 \
    --apiserver https://h:6443 --token t --ca-hash sha256:0 --k8s-version 1.33 \
    >"$rendered"

if grep -n '__[A-Z0-9_]*__' "$rendered"; then
    echo "bootstrap.sh does not fill these placeholders" >&2
    exit 1
fi

sed -n '/path: .*\/join\.sh$/,/path: .*\.service$/s/^ \{10\}//p' "$rendered" >"$join"
if ! grep -q 'kubeadm join' "$join"; then
    echo "join.sh not found in cloud-init.yaml.tmpl" >&2
    exit 1
fi
sh -n "$join"
