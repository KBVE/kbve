#!/bin/sh
# Reads pre-push's ref lines. Exits 0 only when no commit that is new to every known remote
# adds or changes a git-lfs file, so a push without git-lfs leaves no pointer without its
# object. Exits 1 when one does, or when it cannot tell.
while read -r _lref lsha _rref _rsha; do
	case $lsha in
	*[!0]*) ;;
	*) continue ;;
	esac
	paths=$(git log --no-show-signature --format= --name-only --no-renames --diff-filter=d \
		--diff-merges=combined "$lsha" --not --remotes) || exit 1
	[ -n "$paths" ] || continue
	filters=$(printf '%s\n' "$paths" | git check-attr --stdin filter) || exit 1
	case $filters in
	*': filter: lfs'*) exit 1 ;;
	esac
done
exit 0
