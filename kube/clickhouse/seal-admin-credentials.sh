#!/usr/bin/env bash
# seal-admin-credentials.sh — Seal ClickHouse admin credentials
#
# Creates a SealedSecret (clickhouse namespace) with the ClickHouse admin
# connection details that the ch-ingest-grants Job uses to grant the shared
# `kbve_ingest` user (CLUSTER + per-database privileges).
#
# Prerequisites:
#   - kubectl configured with cluster access
#   - kubeseal installed (brew install kubeseal)
#   - sealed-secrets-controller running in kube-system
#
# Usage:
#   ./seal-admin-credentials.sh
#   # or: CH_ADMIN_PASSWORD=<value> ./seal-admin-credentials.sh
#   # Output: kube/clickhouse/manifests/sealed-clickhouse-admin.yaml

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OUTPUT_FILE="${SCRIPT_DIR}/manifests/sealed-clickhouse-admin.yaml"
TARGET_NS="clickhouse"

# --- Preflight checks ---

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

# --- Get credentials ---

CH_ADMIN_URL="${CH_ADMIN_URL:-http://clickhouse-clickhouse-cluster.clickhouse.svc.cluster.local:8123}"
CH_ADMIN_USERNAME="${CH_ADMIN_USERNAME:-admin}"

if [[ -z "${CH_ADMIN_PASSWORD:-}" ]]; then
    echo -n "Enter ClickHouse admin password: "
    read -rs CH_ADMIN_PASSWORD
    echo
fi

if [[ -z "${CH_ADMIN_PASSWORD}" ]]; then
    echo "Error: ClickHouse admin password cannot be empty" >&2
    exit 1
fi

# --- Seal the credentials ---

echo "Sealing ClickHouse admin credentials..."

kubectl create secret generic clickhouse-admin-credentials \
    --namespace="${TARGET_NS}" \
    --from-literal=url="${CH_ADMIN_URL}" \
    --from-literal=username="${CH_ADMIN_USERNAME}" \
    --from-literal=password="${CH_ADMIN_PASSWORD}" \
    --dry-run=client \
    -o yaml \
| kubeseal \
    --controller-name=sealed-secrets-controller \
    --controller-namespace=kube-system \
    --format=yaml \
| awk '{ print } /^metadata:$/ && !done { done = 1
    print "  # Before ClickHouse, which reads the password only when it starts."
    print "  annotations:"
    print "    argocd.argoproj.io/sync-wave: \"-1\"" }' \
> "${OUTPUT_FILE}"

echo ""
echo "Sealed secret written to: ${OUTPUT_FILE}"
echo "Plaintext credentials were never written to disk."
echo ""
echo "Next steps:"
echo "  1. Commit ${OUTPUT_FILE} by a pull request to dev; Argo CD syncs it from main."
echo "  2. ClickHouse reads the password at start, so its pod has to be replaced."
echo "  3. Cube's copy follows within minutes, and Reloader restarts its two deployments."
