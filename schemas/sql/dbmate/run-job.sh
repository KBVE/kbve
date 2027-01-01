#!/bin/sh
#
# run-job.sh -- runs dbmate against production as a Job in kilobase, with the
# migrations of this checkout. .github/workflows/migrations-prod.yml calls it.
#
# Usage: run-job.sh status|up TAG
#
# The log it prints is public, and a failed migration's error can quote a row.
# So only dbmate's own lines about file names are shown.
set -eu
sub=${1:-}
tag=${2:-}
step=${RUN_JOB_STEP:-5}
limit=${RUN_JOB_LIMIT:-660}

case "$sub" in
    status | up) ;;
    *) echo "usage: run-job.sh status|up TAG" >&2; exit 2 ;;
esac
case "$tag" in
    '' | *[!a-z0-9-]*) echo "TAG may hold only a-z, 0-9 and -" >&2; exit 2 ;;
esac

here=$(cd "$(dirname "$0")" && pwd)
template=$here/../../../kube/kilobase/templates/dbmate-runner-job.yaml
job=dbmate-$sub-$tag
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
k() { kubectl -n kilobase "$@"; }

sed -e "s/\${DBMATE_SUBCOMMAND}/$sub/g" -e "s/\${DBMATE_VERSION_TAG}/$tag/g" "$template" >"$tmp/job.yaml"
# Asserted on the rendered file: a preview once applied migrations while
# reporting itself as a status run.
commands=$(grep -E '^ +- (up|status|down|drop|rollback|migrate|load)$' "$tmp/job.yaml" | sed 's/^ *- //')
if [ "$commands" != "$sub" ]; then
    echo "the rendered Job does not run exactly 'dbmate $sub', so nothing was started" >&2
    exit 1
fi

tar -czf "$tmp/migrations.tar.gz" -C "$here" migrations/

# Before the ConfigMap is replaced: a run still starting would unpack the new one.
sh "$here/wait-idle.sh"
# delete-then-create: apply would inline the tarball into the last-applied
# annotation and pass its 256KiB cap.
k delete configmap dbmate-migrations --ignore-not-found
k create configmap dbmate-migrations --from-file=migrations.tar.gz="$tmp/migrations.tar.gz"
k create -f "$tmp/job.yaml"

waited=0
while :; do
    state=$(k get job "$job" -o 'jsonpath={.status.conditions[?(@.status=="True")].type}')
    case " $state " in
        *' Complete '*) result=0; break ;;
        *' Failed '*) result=1; break ;;
    esac
    if [ "$waited" -ge "$limit" ]; then
        echo "$job is still unfinished after ${waited}s" >&2
        result=1
        break
    fi
    sleep "$step"
    waited=$((waited + step))
done

k logs "job/$job" -c dbmate >"$tmp/log" 2>/dev/null || echo "no log from $job" >&2
grep -E '^((Applying|Applied|Pending): [A-Za-z0-9_. ]+|\[[ X]\] [A-Za-z0-9_.]+)$' "$tmp/log" || true

if [ "$result" -ne 0 ]; then
    echo "$job failed. Its full log is kept out of here; a maintainer can read it for 24 hours:" >&2
    echo "  kubectl -n kilobase logs job/$job --all-containers" >&2
fi
exit "$result"
