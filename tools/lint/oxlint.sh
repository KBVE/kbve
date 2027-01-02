#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

members=()
while IFS= read -r member; do
	members+=("$member")
done < <(sed -n "/^packages:/,/^[^ #]/s/^    - '\([^']*\)'.*/\1/p" pnpm-workspace.yaml)

if [ "${#members[@]}" -eq 0 ]; then
	echo "No workspace packages found in pnpm-workspace.yaml" >&2
	exit 1
fi

exec node_modules/.bin/oxlint "$@" "${members[@]}"
