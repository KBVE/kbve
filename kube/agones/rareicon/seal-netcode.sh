#!/usr/bin/env bash
# Seal the netcode signing key for the rareicon game server.
#
# Usage (run once locally -- kubeseal needs the running cluster's public key):
#   ./seal-netcode.sh            # create it; refuses if one already exists
#   ./seal-netcode.sh --rotate   # replace an existing one, see the warning below
#
# The key is generated here and never printed. Nobody needs to read it: the
# server takes it from the environment and the only other party is kubeseal.
# A key that gets echoed is a key in a scrollback buffer.
#
# Output is manifests/sealed-rareicon-netcode.yaml, which IS safe to commit --
# it decrypts only inside this cluster, only as `rareicon-netcode`, and only in
# the `rareicon` namespace.
#
# Pre-reqs:
#   - kubectl context pointing at the target cluster
#   - kubeseal CLI installed (brew install kubeseal)
#   - sealed-secrets-controller running in kube-system
#
# ── What this key does ──────────────────────────────────────────────────────
#
# It signs every ConnectToken the HTTP door mints and the game port checks. A
# player's name travels inside the token in netcode's signed user_data, which is
# what stops a client renaming itself -- and that holds only while the signature
# cannot be forged. The fallback it replaces is thirty-two zero bytes printed in
# apps/rareicon/server/src/listen.rs; the server refuses that key outright
# whenever an Agones sidecar is present.
#
# ── Rotating ────────────────────────────────────────────────────────────────
#
# Rotation invalidates every token minted under the old key. Tokens expire in 60
# seconds and are spent opening a connection, so the blast radius is whoever is
# mid-handshake -- they retry and get in. Already-established sessions are not
# affected: netcode checks the token once, at connect.
#
# The fleet does not pick up a changed secret on its own. After ArgoCD syncs:
#   kubectl -n rareicon rollout restart fleet rareicon-server
# or delete the GameServers and let the autoscaler replace them.

set -euo pipefail

NS="rareicon"
SECRET_NAME="rareicon-netcode"
KEY="private-key"
OUT="$(dirname "$0")/manifests/sealed-${SECRET_NAME}.yaml"
CONTROLLER_NS="kube-system"
CONTROLLER_NAME="sealed-secrets-controller"

ROTATE=0
case "${1:-}" in
    --rotate) ROTATE=1 ;;
    "") ;;
    *)
        echo "unknown argument: $1 (expected --rotate or nothing)" >&2
        exit 1
        ;;
esac

need() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "$1 not found. $2" >&2
        exit 1
    }
}

need kubectl "Install it and point it at the target cluster."
need kubeseal "Install: brew install kubeseal"
need openssl "Install it; this script generates the key with it."

# Refusing to clobber is the point. A second run that silently produced a new
# key would look identical to a no-op in the diff -- a changed blob is a changed
# blob -- and the fleet would keep running on the old one until someone
# restarted it, which is a confusing place to discover the swap.
if [[ -f "${OUT}" && "${ROTATE}" -eq 0 ]]; then
    echo "${OUT} already exists." >&2
    echo "Re-run with --rotate to replace it, and read the rotation note in this script first." >&2
    exit 1
fi

# The controller has to be reachable before a key is generated, so a missing
# kube context fails before there is a secret sitting in a shell variable.
if ! kubectl get deployment "${CONTROLLER_NAME}" -n "${CONTROLLER_NS}" >/dev/null 2>&1; then
    echo "no ${CONTROLLER_NAME} in ${CONTROLLER_NS} -- is kubectl pointed at the right cluster?" >&2
    exit 1
fi

# 32 bytes, hex-encoded: exactly what `listen::private_key` hex-decodes and
# asserts the length of. --from-literal rather than --from-file so no temporary
# file holding the key is ever written to disk.
PRIVATE_KEY="$(openssl rand -hex 32)"

# No --scope flag, so the seal is strict: name AND namespace bound. This blob
# cannot be decrypted as a different secret name, and cannot be moved to another
# namespace. Widening that to namespace-wide or cluster-wide would let a
# SealedSecret written elsewhere in the repo mint tokens for this game.
kubectl create secret generic "${SECRET_NAME}" \
    --namespace="${NS}" \
    --from-literal="${KEY}=${PRIVATE_KEY}" \
    --dry-run=client -o yaml \
| kubeseal \
    --controller-namespace="${CONTROLLER_NS}" \
    --controller-name="${CONTROLLER_NAME}" \
    --format=yaml \
> "${OUT}"

unset PRIVATE_KEY

echo "Sealed → ${OUT}"
if [[ "${ROTATE}" -eq 1 ]]; then
    echo "Rotated. After ArgoCD syncs:"
    echo "  kubectl -n ${NS} rollout restart fleet rareicon-server"
else
    echo "Commit it, then turn on \`automated\` in kube/agones/rareicon/application.yaml."
fi
