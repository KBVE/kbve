#!/usr/bin/env bash
# Seals GOOGLE_OAUTH_CLIENT_ID and GOOGLE_OAUTH_SECRET from the repo's .env for
# GoTrue. Offline: it uses the committed cert.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ENV_FILE="${ENV_FILE:-${ROOT}/.env}"
OUT="${ROOT}/kube/auth/manifests/sealed-google-secrets.yaml"

read_env() {
    local value
    value="$(sed -nE "s/^(export )?$1=//p" "${ENV_FILE}" | tail -1 | tr -d "\"'\r")"
    [[ -n "${value}" ]] || { echo "$1 is not set in ${ENV_FILE}" >&2; return 1; }
    printf '%s' "${value}"
}

client_id="$(read_env GOOGLE_OAUTH_CLIENT_ID)"
client_secret="$(read_env GOOGLE_OAUTH_SECRET)"

sealed="$(kubectl create secret generic google-oauth-config \
    --namespace=kilobase \
    --from-file=client-id=<(printf '%s' "${client_id}") \
    --from-file=client-secret=<(printf '%s' "${client_secret}") \
    --dry-run=client -o yaml |
    kubeseal --cert "${ROOT}/kube/sealed-secrets/pub-cert.pem" --format=yaml)"
printf '%s\n' "${sealed}" >"${OUT}"
echo "sealed ${OUT}"
