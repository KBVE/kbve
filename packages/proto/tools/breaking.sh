#!/usr/bin/env bash
# Compares against dev from a plain copy: buf's own git input clones the
# repository, which fails on CI's partial checkout.
set -euo pipefail

cd "$(dirname "$0")/.."
old=$(mktemp -d)
trap 'rm -rf "$old"' EXIT
git -C "$(git rev-parse --show-toplevel)" archive origin/dev packages/proto/kbve packages/proto/buf.yaml | tar -x -C "$old"
buf breaking --against "$old/packages/proto"
