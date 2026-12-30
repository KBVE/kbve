#!/bin/sh
# Generation has just run: whatever it changed was not committed.
set -eu
cd "$(dirname "$0")"
stale=$(git status --porcelain -- src/gen src/descriptor.binpb)
[ -z "$stale" ] && exit 0
printf '%s\n' "$stale" >&2
echo "src/ is behind schemas/proto: run moon run kbve-proto:generate kbve-proto:descriptor and commit the result" >&2
exit 1
