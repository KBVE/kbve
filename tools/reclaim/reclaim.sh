#!/usr/bin/env bash
# Lists, or with --apply removes, what parallel sessions leave behind once it
# holds nothing origin/dev lacks. Subjects and patches must match, and unmerged
# merge commits are kept because git cherry does not examine their contents.
#
#   moon run reclaim:report
#   moon run reclaim:sweep
#   RECLAIM_IDLE_DAYS=1 moon run reclaim:sweep
set -euo pipefail

apply=false
[[ ${1:-} == --apply ]] && apply=true
idle_days=${RECLAIM_IDLE_DAYS:-3}
targets_glob=${RECLAIM_TARGETS:-/private/tmp/claude-$(id -u)/*/*/scratchpad/*target*}

root=$(git rev-parse --show-toplevel)
cd "$root"
git fetch -q origin dev
landed=$(mktemp)
trap 'rm -f "$landed"' EXIT
# Each subject is kept twice, as landed and without the " (#N)" a squash merge
# adds. A branch of several commits lands under one subject, so its other
# commits read as not landed and it is kept.
git log origin/dev --format=%s -n 5000 | sed -E 'p; s/ \(#[0-9]+\)$//' >"$landed"

now=$(date +%s)
cutoff=$((now - idle_days * 86400))
mtime() { stat -f %m "$1" 2>/dev/null || stat -c %Y "$1"; }
size() { du -sh "$1" 2>/dev/null | cut -f1; }

all_landed() {
	local subject merges
	merges=$(git -C "$1" rev-list --merges "origin/dev..$2") || return 1
	[[ -z $merges ]] || return 1
	while IFS= read -r subject; do
		grep -qxF -- "$subject" "$landed" || return 1
	done < <(git -C "$1" log --format=%s "origin/dev..$2")
	# Two changes can share a subject, so the patch has to be on dev as well.
	local patches
	patches=$(git -C "$1" cherry origin/dev "$2") || return 1
	! grep -q '^+' <<<"$patches"
}

claims() { python3 "$root/tools/agentic/claims.py" "$@"; }

# Only a clean answer frees a path: a check that fails keeps it. With --apply
# the path is claimed too, so nobody takes it up before it is gone.
held() {
	local holder ask=(check --tree)
	if $apply; then ask=(claim --removing --note reclaim --pid $$); fi
	holder=$(claims "${ask[@]}" "$1" 2>&1) && return 1
	holder=${holder##*$'\n'}
	echo "  keep $1 (held: ${holder#held: })"
}

let_go() { if $apply; then claims release --pid $$ "$1" || true; fi; }

act() {
	echo "  $1"
	if $apply; then shift; "$@"; fi
}

echo "backup branches"
for branch in $(git branch --list 'backup/*' --format='%(refname:short)'); do
	if all_landed . "$branch"; then
		act "drop $branch" git branch -D -q "$branch"
	else
		echo "  keep $branch (commits not on origin/dev)"
	fi
done

# Idleness is read from HEAD and its commit: the index and the HEAD log are
# both rewritten by housekeeping (status, reflog expiry) that did no work.
# Edits since the last commit, untracked files included, are kept by status.
echo "worktrees idle ${idle_days}d+"
git worktree list --porcelain | awk '/^worktree /{print substr($0, 10)}' | tail -n +2 |
	while IFS= read -r tree; do
		[[ -d $tree ]] || continue
		gitdir=$(git -C "$tree" rev-parse --absolute-git-dir)
		touched=$(mtime "$gitdir/HEAD")
		committed=$(git -C "$tree" log -1 --format=%ct)
		((committed > touched)) && touched=$committed
		if ((touched > cutoff)); then
			continue
		elif held "$tree"; then
			continue
		elif [[ -n $(git -C "$tree" status --porcelain) ]]; then
			echo "  keep $tree (uncommitted edits)"
		elif ! all_landed "$tree" HEAD; then
			echo "  keep $tree (commits not on origin/dev)"
		else
			# No live lock stood when held ran, so this clears a dead one; git
			# then refuses a lock taken since.
			if $apply; then git worktree unlock "$tree" 2>/dev/null || true; fi
			act "drop $tree ($(size "$tree"))" git worktree remove --force "$tree" || echo "  keep $tree"
		fi
		let_go "$tree"
	done
$apply && git worktree prune

# A cargo target dir is only build output; its deps/ is rewritten by every
# build, so its age is how long since anything compiled into it.
echo "cargo target dirs idle ${idle_days}d+"
shopt -s nullglob
for target in $targets_glob; do
	newest=0
	for marker in "$target"/*/deps "$target"/*/*/deps "$target"; do
		[[ -e $marker ]] && (( $(mtime "$marker") > newest )) && newest=$(mtime "$marker")
	done
	((newest > cutoff)) && continue
	held "$target" && continue
	act "drop $target ($(size "$target"))" rm -rf "$target"
	let_go "$target"
done

echo "superseded crate builds"
deps_dirs=()
while IFS= read -r tree; do
	for deps in "$tree"/target/*/deps "$tree"/target/*/*/deps; do deps_dirs+=("$deps"); done
done < <(git worktree list --porcelain | awk '/^worktree /{print substr($0, 10)}')
for target in $targets_glob; do
	for deps in "$target"/*/deps "$target"/*/*/deps; do deps_dirs+=("$deps"); done
done
if ((${#deps_dirs[@]})); then
	python3 tools/reclaim/superseded.py $($apply && echo --apply) "${deps_dirs[@]}"
fi

# rustc keeps one incremental dir per crate hash and, like deps/, never drops
# the superseded ones; in the workspace target they outweighed deps/ four to
# one. A live build touches its own dir, so idleness cannot catch it mid-write.
echo "incremental caches idle ${idle_days}d+"
for deps in "${deps_dirs[@]}"; do
	incremental=${deps%/deps}/incremental
	[[ -d $incremental ]] || continue
	stale=$(find "$incremental" -mindepth 1 -maxdepth 1 -type d -mtime +"$idle_days" | wc -l | tr -d ' ')
	((stale)) || continue
	act "drop $stale in $incremental" find "$incremental" -mindepth 1 -maxdepth 1 -type d -mtime +"$idle_days" -exec rm -rf {} +
done

# Named volumes hold state no rebuild returns (dbmate_pgdata, the fc-* build
# caches), so only anonymous ones go; docker 23+ prunes nothing else by default.
image_days=${RECLAIM_IMAGE_DAYS:-14}
echo "docker: build cache idle ${idle_days}d+, images unused ${image_days}d+, anonymous volumes"
if command -v docker >/dev/null && docker info >/dev/null 2>&1; then
	docker system df | sed 's/^/  /'
	if $apply; then
		docker builder prune -af --filter "until=$((idle_days * 24))h" | tail -1
		docker image prune -af --filter "until=$((image_days * 24))h" | tail -1
		docker volume prune -f | tail -1
	fi
else
	echo "  docker not running"
fi

echo "workspace target/ is $(size target)"
$apply || echo "dry run: moon run reclaim:sweep to remove"
