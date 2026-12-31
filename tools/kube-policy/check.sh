#!/bin/sh
# Renders the Argo apps a change reaches and fails if a Deny policy refuses
# anything in them, so a chart bump fails its pull request instead of
# Argo's sync. Arguments go to render.py: --all, or --changed <base sha>.
# With none, a pull request in CI checks what it changed against its base
# and anything else checks every app.
# The kube tree is kube/, or KUBE_POLICY_DIR; without one this prints SKIP and passes.
set -eu
cd "$(dirname "$0")/../.."
check=check.sh
. tools/kube-policy/kube-tree.sh
if [ $# -eq 0 ]; then
    set -- --all
    if [ "${KUBE_POLICY_WORKSPACE+x}" != x ] && [ -n "${GITHUB_BASE_REF:-}" ] && base=$(git merge-base "origin/$GITHUB_BASE_REF" HEAD); then
        set -- --changed "$base"
    fi
fi
# In CI helm, kustomize and kyverno are downloaded at the versions Argo and the
# cluster run; anywhere else they come from PATH.
if [ "${GITHUB_ACTIONS:-}" = true ]; then
    PATH="$(sh tools/kube-policy/install-tools.sh):$PATH"
fi
POLICIES="$tree/kyverno/policies/nodes-proxy-grant.yaml"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
python3 tools/kube-policy/render.py "$out" "$@"
if [ -z "$(ls "$out")" ]; then
    if [ "$1" = --all ]; then
        echo "check.sh: no app rendered; does KUBE_POLICY_REPO match the Applications' repoURL?" >&2
        exit 1
    fi
    echo "no app reached by this change"
    exit 0
fi
if [ "${KUBE_POLICY_WORKSPACE+x}" = x ]; then
    kyverno apply "$POLICIES" --resource "$out"
else
    for p in $POLICIES; do
        kyverno apply "$p" --resource "$out"
    done
fi
