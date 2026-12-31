#!/bin/sh
# Point an app's manifests at its published image and push that to the default
# branch, from a CI deploy job.
#
#   deploy-push.sh <app>
#
# A deploy job used to sync, commit and push once, from the commit its pipeline
# started on. Any push to the deployment branch in between -- another release, a parallel
# session, a merge -- made that push a non-fast-forward rejection, and the job
# failed with the image built and the manifest never moved: irc-gateway lost
# that race twice in one day and was repinned by hand both times.
#
# Each attempt therefore starts from the newest tip, so a lost race costs a
# retry rather than a release. If the tip has moved on to a newer version of
# the same app, that release's own deploy job owns the manifest and this one
# steps aside, as kbve-web's pull-request deploy already does.
#
# Runs from a GitHub Actions job. GH_TOKEN must be able to push to the deploy
# branch (DEPLOY_BRANCH, dev when unset; set it explicitly to promote main); the runner supplies GITHUB_SERVER_URL
# and GITHUB_REPOSITORY.

set -eu

# The loop checks out the newest tip, which may hold a different copy of this
# file, and sh reads a script as it runs it.
if [ -z "${DEPLOY_PUSH_DETACHED:-}" ]; then
	copy=$(mktemp)
	cp "$0" "$copy"
	DEPLOY_PUSH_DETACHED=1 exec sh "$copy" "$@"
fi

app=${1:?usage: deploy-push.sh <app>}
: "${GH_TOKEN:?GH_TOKEN is not in the environment of this job; it has to be a token that can push to the deploy branch}"
: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set; this is meant to run from a GitHub Actions job}"

server=${GITHUB_SERVER_URL:-https://github.com}
remote="https://x-access-token:${GH_TOKEN}@${server#https://}/${GITHUB_REPOSITORY}.git"
branch=${DEPLOY_BRANCH:-dev}
attempts=5

built=$(sh tools/version-sync/sync.sh version "$app")

git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git config user.name "github-actions[bot]"

n=1
while :; do
	git fetch -q "$remote" "$branch"
	git checkout -q -B deploy-base FETCH_HEAD

	tip=$(sh tools/version-sync/sync.sh version "$app")
	if [ "$tip" != "$built" ]; then
		echo "$branch has moved from $app $built to $tip; that release deploys itself"
		exit 0
	fi

	sh tools/version-sync/sync.sh deploy "$app"
	if git diff --quiet; then
		echo "manifests already at $app $built"
		exit 0
	fi

	git commit -q -am "chore($app): sync deployment to the published image [skip ci]"
	if git push -q "$remote" "HEAD:$branch"; then
		echo "deployed $app $built"
		exit 0
	fi

	if [ "$n" -ge "$attempts" ]; then
		echo "lost the push to $branch $attempts times; $app $built is built but not deployed" >&2
		exit 1
	fi
	n=$((n + 1))
	echo "push lost a race with another commit; retrying from the new tip ($n/$attempts)"
	sleep $((n * 3))
done
