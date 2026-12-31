#!/bin/sh
# Delete an app's deploy branches older than the version just opened for review.
#
#   prune-deploy-branches.sh <app> <version>
#
# Each release opens a pull request from deploy/<app>-<version> with auto-merge
# enabled. When two releases go out close together the newer one merges and the
# older stays open, still armed: a retried check on it would merge and repoint
# production at the older image. kbve-web 1.0.308's request sat open like that
# after 1.0.309 and 1.0.311 had shipped.
#
# GitHub closes a pull request whose head branch is deleted, so removing the
# branch disarms it with nothing more than the push token the job already
# holds; closing it outright would need a token that can write pull requests.
# Only branches whose suffix is a plain version and is lower than <version> are
# touched.
#
# Runs from a GitHub Actions job: GH_TOKEN must be able to push, and the runner
# supplies GITHUB_SERVER_URL and GITHUB_REPOSITORY.

set -eu

app=${1:?usage: prune-deploy-branches.sh <app> <version>}
version=${2:?usage: prune-deploy-branches.sh <app> <version>}
: "${GH_TOKEN:?GH_TOKEN is not in the environment of this job}"
: "${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set; this is meant to run from a GitHub Actions job}"

server=${GITHUB_SERVER_URL:-https://github.com}
remote="https://x-access-token:${GH_TOKEN}@${server#https://}/${GITHUB_REPOSITORY}.git"
prefix="deploy/$app-"

# 0 when $1 is a lower dotted version than $2. busybox sort has no -V.
older() {
	awk -v a="$1" -v b="$2" 'BEGIN {
		n = split(a, x, "."); m = split(b, y, ".")
		for (i = 1; i <= (n > m ? n : m); i++) {
			if (x[i] + 0 < y[i] + 0) exit 0
			if (x[i] + 0 > y[i] + 0) exit 1
		}
		exit 1
	}'
}

git ls-remote --heads "$remote" "refs/heads/$prefix*" | while read -r _ ref; do
	branch=${ref#refs/heads/}
	other=${branch#"$prefix"}
	case $other in
	'' | *[!0-9.]*) continue ;;
	esac
	if older "$other" "$version"; then
		git push -q "$remote" --delete "$branch"
		echo "disarmed $branch: superseded by $app $version"
	fi
done
