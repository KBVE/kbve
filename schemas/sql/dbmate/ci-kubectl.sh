#!/bin/sh
# Puts the cluster's version of kubectl on the PATH of a GitHub Actions job.
set -eu
VERSION=v1.36.6
SHA256=29818b6729dc9262b692307470d0558d027725e738be5dd47c760261868a2634
bin=$RUNNER_TEMP/kubectl-bin
mkdir -p "$bin"
curl -fsSL --retry 3 -o "$bin/kubectl" "https://dl.k8s.io/release/$VERSION/bin/linux/amd64/kubectl"
echo "$SHA256  $bin/kubectl" | sha256sum -c -
chmod 755 "$bin/kubectl"
echo "$bin" >>"$GITHUB_PATH"
