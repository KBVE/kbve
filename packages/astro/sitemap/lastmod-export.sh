#!/bin/sh
# lastmod-export.sh <out.json> <path>...
#
# Writes {"repo/relative/path": "<ISO commit date>"} for every file under the
# given paths, newest commit first, for lastmod.mjs to read through
# SITEMAP_LASTMOD_FILE where git is out of reach (an image build copies the
# tree without .git). Plain sh, git and awk, because the runners that build
# images are not promised node.
#
# A shallow clone's boundary commits are left out: with no parent, each one
# lists every file in the tree as changed on its date, and a wrong date is a
# worse recrawl signal than none. Deepen the clone first for real dates.
set -eu

out=$1
shift

cd "$(git rev-parse --show-toplevel)"

# `^<sha>` excludes a boundary commit and, having no parents here, nothing else.
exclude=""
shallow=$(git rev-parse --git-path shallow)
if [ -s "$shallow" ]; then
	for sha in $(cat "$shallow"); do
		exclude="$exclude ^$sha"
	done
fi

# shellcheck disable=SC2086 # the shas are hex and meant to split
git log --format=%cI --name-only --no-merges HEAD $exclude -- "$@" | awk '
	BEGIN { printf "{" }
	/^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/ { date = $0; next }
	NF && !($0 in seen) {
		seen[$0] = 1
		gsub(/\\/, "\\\\"); gsub(/"/, "\\\"")
		printf "%s\"%s\":\"%s\"", (n++ ? "," : ""), $0, date
	}
	END { print "}" }
' > "$out"

echo "lastmod-export: $(grep -o '":"' "$out" | wc -l | tr -d ' ') paths -> $out"
