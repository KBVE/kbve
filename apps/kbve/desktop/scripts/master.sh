#!/usr/bin/env bash
# Types an instruction into the desktop app's master agent (tmux socket `handy`).
set -euo pipefail

session=handy-master

usage() {
	echo "usage: moon run kbve-desktop:master -- spawn <issue>... | say <text>" >&2
	exit 64
}

[ $# -gt 0 ] || usage
case "$1" in
spawn)
	shift
	[ $# -gt 0 ] || usage
	refs=()
	for n in "$@"; do
		n="${n#\#}"
		[[ "$n" =~ ^[0-9]+$ ]] || { echo "not an issue number: $n" >&2; exit 64; }
		refs+=("#$n")
	done
	msg="The owner hands out ${refs[*]}: run \`handy spawn\` for each, then review their MRs as AGENTS.md describes."
	;;
say)
	shift
	[ $# -gt 0 ] || usage
	msg="$*"
	;;
*) usage ;;
esac

answer="$(mktemp "${TMPDIR:-/tmp}/kbve-desktop-master.XXXXXX")"
trap 'rm -f "$answer"' EXIT

# macOS has no timeout(1): the alarm outlives exec and ends a client that gets no answer.
# The client hands its stdout to the server, and a frozen one would hold a pipe open: hence a file.
tm() {
	local rc=0
	# The outer redirect drops only bash's own "Alarm clock" notice.
	{ perl -e 'alarm shift; exec @ARGV' 5 tmux -L handy "$@" >"$answer" 2>&3 || rc=$?; } 3>&2 2>/dev/null
	if [ "$rc" -eq 142 ]; then
		echo "the session server is not answering" >&2
		exit 75
	fi
	cat "$answer"
	return "$rc"
}

undelivered() {
	echo "not delivered: $session cannot be reached, nothing was sent. The desktop app shows whether it runs${1:+: $1}" >&2
	exit 75
}

# tmux says "no server running" of a live server too busy to accept, so only a server that
# answered can say there is no master.
if ! said="$( (tm has-session -t "$session") 2>&1)"; then
	case "$said" in
	*"can't find session"*) echo "no $session session: start the master from the desktop app" >&2; exit 1 ;;
	esac
	undelivered "$said"
fi
cmd="$(tm display-message -p -t "$session" '#{pane_current_command}')" || undelivered
case "$cmd" in
'' | bash | zsh | sh | fish | dash) echo "$session is at a shell, not an agent" >&2; exit 1 ;;
esac

state="${TMPDIR:-/tmp}"
state="${state%/}/kbve-desktop-handy"

# Only the app types to the master: it sees to it that Enter lands on the message and not on a
# permission prompt (src-tauri/handy/src/devops/relay.rs). One file per report, moved into place whole,
# named to sort by time.
mkdir -p "$state/inbox.d"
name="$(printf '%020d-%d' "$(date +%s)000000000" "$$")"
printf '[owner] %s\n' "${msg//$'\n'/ }" >"$state/inbox.d/.$name"
mv "$state/inbox.d/.$name" "$state/inbox.d/$name"
echo "queued for $session; the app hands it over within a minute of its input box being free"
