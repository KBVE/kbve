#!/usr/bin/env bash
# seal-stalwart-hook-secret.sh — Seal the shared bearer secret that
# Stalwart presents when calling the mail service MTA hook endpoint.
#
# Pipeline that:
#   1. Copies the live token (or reads one from env)
#   2. Wraps it in a Kubernetes Secret (kubectl --dry-run)
#   3. Encrypts it via kubeseal (cluster public key)
#   4. Writes ONLY the SealedSecret YAML to the repo
#
# The plaintext secret exists only in memory between pipe stages.
#
# The mail deployment reads it as STALWART_HOOK_SECRET (optional
# secretKeyRef — the pod runs without it, but the hook endpoint
# answers 503 until the secret exists). The SAME value must be set as
# the Bearer token in Stalwart admin: MTA Hooks -> httpAuth -> Bearer.
#
# Stalwart presents one bearer to whatever the hook URL resolves to, so the
# default copies the live token, from herbmail or else mail, rather than
# ask for a new one -- supply STALWART_HOOK_SECRET only to rotate,
# and rotate Stalwart's side in the same change.
#
# Usage:
#   ./seal-stalwart-hook-secret.sh
#   # or seal a value you supply instead of the live one:
#   STALWART_HOOK_SECRET='<token>' ./seal-stalwart-hook-secret.sh
#
# After sealing:
#   1. Add sealed-stalwart-hook-secret.yaml to manifest/kustomization.yaml
#   2. Commit + push — ArgoCD syncs it, reloader restarts mail
#   3. Paste the same value into the Stalwart admin MTA hook config

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUTPUT_FILE="${SCRIPT_DIR}/manifests/sealed-stalwart-hook-secret.yaml"
TARGET_NS="mail"
SOURCE_NAMESPACES=("herbmail" "mail")

for cmd in kubectl kubeseal; do
    if ! command -v "$cmd" &>/dev/null; then
        echo "Error: $cmd is not installed or not in PATH" >&2
        exit 1
    fi
done

if ! kubectl cluster-info &>/dev/null; then
    echo "Error: Cannot connect to Kubernetes cluster" >&2
    exit 1
fi

if ! kubectl get deployment sealed-secrets-controller -n kube-system &>/dev/null; then
    echo "Error: sealed-secrets-controller not found in kube-system namespace" >&2
    exit 1
fi

if [[ -z "${STALWART_HOOK_SECRET:-}" ]]; then
    SOURCE_NS=""
    for ns in "${SOURCE_NAMESPACES[@]}"; do
        if kubectl get secret stalwart-hook-secret -n "${ns}" &>/dev/null; then
            SOURCE_NS="${ns}"
            break
        fi
    done
    if [[ -z "${SOURCE_NS}" ]]; then
        echo "Error: no stalwart-hook-secret in ${SOURCE_NAMESPACES[*]} to copy from." >&2
        echo "       Set STALWART_HOOK_SECRET to the token Stalwart presents." >&2
        exit 1
    fi
    echo "Copying the live hook token from ${SOURCE_NS}/stalwart-hook-secret..."
    STALWART_HOOK_SECRET="$(
        kubectl get secret stalwart-hook-secret -n "${SOURCE_NS}" \
            -o jsonpath='{.data.secret}' | base64 -d
    )"
fi

if [[ -z "${STALWART_HOOK_SECRET}" ]]; then
    echo "Error: hook secret cannot be empty" >&2
    exit 1
fi

echo "Sealing Stalwart hook secret into ${TARGET_NS} namespace..."

echo -n "${STALWART_HOOK_SECRET}" \
| kubectl create secret generic stalwart-hook-secret \
    --namespace="${TARGET_NS}" \
    --from-file=secret=/dev/stdin \
    --dry-run=client \
    -o yaml \
| kubeseal \
    --controller-name=sealed-secrets-controller \
    --controller-namespace=kube-system \
    --format=yaml \
> "${OUTPUT_FILE}"

echo ""
echo "Sealed secret written to: ${OUTPUT_FILE}"
echo ""
echo "Next steps:"
echo "  1. Add sealed-stalwart-hook-secret.yaml to manifest/kustomization.yaml"
echo "  2. git add + commit + push — ArgoCD syncs it"
echo "  3. Nothing to change in Stalwart unless you passed STALWART_HOOK_SECRET;"
echo "     the copied token is the one it already presents."
