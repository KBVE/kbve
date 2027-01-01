#!/bin/sh
#
# wait-idle.sh -- returns once no dbmate-up Job in kilobase is unfinished, or
# fails naming those that are. Cancelling a CI job leaves its Job running.
# Not dbmate's own lock: a run waiting for that deadlocks with CREATE INDEX
# CONCURRENTLY and leaves the index invalid.
#
# Usage: wait-idle.sh [seconds], default 660: a Job's activeDeadlineSeconds is 600.
set -eu
limit=${1:-660}
step=${WAIT_IDLE_STEP:-5}
waited=0

while :; do
    jobs=$(kubectl -n kilobase get jobs -l app.kubernetes.io/name=dbmate-runner \
        -o 'jsonpath={range .items[*]}{.metadata.name}{" "}{.status.conditions[?(@.status=="True")].type}{"\n"}{end}')
    busy=$(printf '%s\n' "$jobs" | awk '$1 ~ /^dbmate-up-/ { for (i = 2; i <= NF; i++) if ($i == "Complete" || $i == "Failed") next; print $1 }')
    [ -n "$busy" ] || exit 0
    if [ "$waited" -ge "$limit" ]; then
        echo "still unfinished after ${waited}s, so nothing was started:" >&2
        echo "$busy" >&2
        exit 1
    fi
    [ "$waited" -gt 0 ] || echo "waiting for an earlier run to finish: $(echo "$busy" | tr '\n' ' ')"
    sleep "$step"
    waited=$((waited + step))
done
