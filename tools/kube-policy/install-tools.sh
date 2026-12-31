#!/bin/sh
# Downloads helm, kustomize and kyverno at the versions below, checks each archive against
# its sha256, and prints the directory that holds the three (the only thing on stdout).
# Linux x86-64 only: the sums are of those archives. helm and kustomize are the versions
# Argo's repo server runs and kyverno the cluster's; change a version together with its sum.
# KUBE_POLICY_TOOLS names the directory to put them in; the default is a new temporary one.
set -eu
HELM_VERSION=v4.2.1
HELM_SHA256=479dca836e5b45e8bd222400c5591b0e3a647378f03ff96597180db97c17fdae
KUSTOMIZE_VERSION=v5.8.3
KUSTOMIZE_SHA256=cb9e31198d3f63b44848bd0afc4c8efc56e6cfef9c93a4a39a211940e6decd61
KYVERNO_VERSION=v1.19.2
KYVERNO_SHA256=357eaf1df8bc24ddd5a73979fadeaae6a032e8710f11af264229756e4956bf4a

if [ "$(uname -s)-$(uname -m)" != Linux-x86_64 ]; then
    echo "install-tools.sh: the pinned downloads are for Linux x86-64, not $(uname -s) $(uname -m)" >&2
    exit 1
fi
bin=${KUBE_POLICY_TOOLS:-$(mktemp -d)}
mkdir -p "$bin"
bin=$(cd "$bin" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
curl -fsSLo helm.tgz "https://get.helm.sh/helm-${HELM_VERSION}-linux-amd64.tar.gz"
curl -fsSLo kustomize.tgz "https://github.com/kubernetes-sigs/kustomize/releases/download/kustomize%2F${KUSTOMIZE_VERSION}/kustomize_${KUSTOMIZE_VERSION}_linux_amd64.tar.gz"
curl -fsSLo kyverno.tgz "https://github.com/kyverno/kyverno/releases/download/${KYVERNO_VERSION}/kyverno-cli_${KYVERNO_VERSION}_linux_x86_64.tar.gz"
printf '%s  helm.tgz\n%s  kustomize.tgz\n%s  kyverno.tgz\n' "$HELM_SHA256" "$KUSTOMIZE_SHA256" "$KYVERNO_SHA256" | sha256sum -c - >&2
tar xzf helm.tgz --strip-components=1 -C "$bin" linux-amd64/helm
tar xzf kustomize.tgz -C "$bin" kustomize
tar xzf kyverno.tgz -C "$bin" kyverno
echo "$bin"
