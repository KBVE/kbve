#!/bin/sh
# Runs a hook under the first python that starts; Windows puts a store placeholder on PATH as python3.
f=$1
shift
[ -f "$f" ] || exit 0
# The install folder too: an app started before python was installed keeps its old PATH.
for py in python3 python py "${LOCALAPPDATA:-/nonexistent}"/Programs/Python/Python3*/python.exe; do
	case $(command -v "$py") in
	'') continue ;;
	*WindowsApps*) "$py" -I -c '' >/dev/null 2>&1 || continue ;;
	esac
	exec "$py" -I "$f" "$@"
done
if [ "${KBVE_AGENT_ROLE:-}" = worker ]; then
	echo >&2 "refused: no python here to run $f, and a worker does not run unguarded"
	exit 2
fi
echo >&2 "warning: no python here, so $f did not run"
exit 1
