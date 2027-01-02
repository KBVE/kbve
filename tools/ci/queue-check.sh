#!/usr/bin/env bash
set -euo pipefail

: "${PR:?}" "${GITHUB_REPOSITORY:?}"
ref=refs/heads/gh-readonly-queue/main/pr-$PR-
sha=
for _ in $(seq "${TRIES:-30}"); do
    sha=$(gh api "repos/$GITHUB_REPOSITORY/git/matching-refs/${ref#refs/}" --jq '.[0].object.sha // empty')
    [ -z "$sha" ] || break
    sleep "${PAUSE:-10}"
done
if [ -z "$sha" ]; then
    echo "::notice::#$PR did not enter the merge queue, so there is nothing to check"
    exit 0
fi

git fetch -q --depth 1 origin "$sha"
git checkout -q --detach "$sha"
conclusion=success
node tools/ci/images.mjs --ready || conclusion=failure
gh api "repos/$GITHUB_REPOSITORY/check-runs" -f name='Release images' -f head_sha="$sha" \
    -f status=completed -f conclusion="$conclusion" \
    -f details_url="${GITHUB_SERVER_URL:-https://github.com}/$GITHUB_REPOSITORY/actions/runs/${GITHUB_RUN_ID:-0}" \
    --jq '"\(.name) is \(.conclusion) on \(.head_sha)"'
[ "$conclusion" = success ]
