#!/usr/bin/env bash
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../.." && pwd)
out="$root/kube/metrics/manifests/metrics-triage-github-sealedsecret.yaml"
die() { echo "github-token.sh: $*" >&2; exit 1; }
for tool in kubectl kubeseal curl; do
    command -v "$tool" >/dev/null || die "$tool is not installed"
done

token=${METRICS_GITHUB_TOKEN:-}
if [ -z "$token" ]; then
    cat <<'TEXT'
Make a token at https://github.com/settings/personal-access-tokens/new
  Resource owner      KBVE
  Repository access   only KBVE/kbve
  Permissions         Issues: Read and write
TEXT
    read -r -s -p "Paste it here (it is not shown): " token
    echo
fi
token=$(printf '%s' "$token" | tr -d '[:space:]')
[[ $token == github_pat_* ]] || die "not a fine-grained token; those start with github_pat_"

answer=$(printf 'header = "Authorization: Bearer %s"\n' "$token" |
    curl -sS --max-time 20 -K - -o /dev/null -D - https://api.github.com/repos/KBVE/kbve) || die "GitHub did not answer"
status=$(printf '%s' "$answer" | sed -n '1s/^[^ ]* \([0-9]*\).*/\1/p')
[ "$status" = 200 ] || die "GitHub refused the token (HTTP $status)"
expires=$(printf '%s' "$answer" | tr -d '\r' | sed -n 's/^github-authentication-token-expiration: //Ip')

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT
printf '%s' "$token" |
    kubectl create secret generic metrics-triage-github --namespace=kbve \
        --from-file=token=/dev/stdin --dry-run=client -o yaml |
    kubeseal --controller-name=sealed-secrets-controller --controller-namespace=kube-system --format=yaml > "$tmp"
grep -q '^kind: SealedSecret' "$tmp" || die "kubeseal made no SealedSecret"
cat "$tmp" > "$out"
echo "==> GitHub takes the token${expires:+; it expires $expires}"
echo "==> sealed in ${out#"$root"/}, which is safe to commit"
