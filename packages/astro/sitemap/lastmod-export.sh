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
#
# A file that is still as it was copied here takes its date from moved-dates.txt.
set -eu

moved=$(cd "$(dirname "$0")" && pwd)/moved-dates.txt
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

{
	sed 's/^/moved /' "$moved"
	git ls-tree -r --abbrev=12 HEAD -- "$@" | sed 's/^/tree /'
	# shellcheck disable=SC2086 # the shas are hex and meant to split
	git log --format=%cI --name-only --no-merges HEAD $exclude -- "$@" | sed 's/^/log /'
} | awk '
	BEGIN { printf "{" }
	function put(path, date) {
		if (path in seen) return
		seen[path] = 1
		gsub(/\\/, "\\\\", path); gsub(/"/, "\\\"", path)
		printf "%s\"%s\":\"%s\"", (n++ ? "," : ""), path, date
	}
	$1 == "moved" { for (i = 3; i <= NF; i++) then_[$i] = $2; next }
	$1 == "tree" {
		blob = substr($4, 1, 12)
		if (blob in then_) put(substr($0, index($0, "\t") + 1), then_[blob])
		next
	}
	{ sub(/^log /, "") }
	/^[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T/ { date = $0; next }
	NF { put($0, date) }
	END { print "}" }
' > "$out"

echo "lastmod-export: $(grep -o '":"' "$out" | wc -l | tr -d ' ') paths -> $out"
