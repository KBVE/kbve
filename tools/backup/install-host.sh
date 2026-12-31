#!/bin/bash
# Gives the backup host job (the GitLab pipeline that runs `backup run --host`) a cluster
# credential of its own: a token for the ServiceAccount the host rows of targets.json
# name (access.service_account) that lasts BACKUP_CREDENTIAL_DAYS (90), stored as the CI
# variable those rows name (access.token.ci_variable) for the environment backup-host
# only. Then it ends every earlier credential, and adds the hourly BACKUP_HOST=due
# schedule if missing. Nothing here is GitHub: the host job and its schedule stay on GitLab.
# REPO (the GitLab project, group/name) and BACKUP_HOST_SERVER (the cluster API URL the
# hosts reach) have no default; BACKUP_DATA_DIR is the folder whose targets.json to read.
# Owner only: needs admin kubectl and a glab login that may write variables,
# environments and schedules. Run it again at any time to rotate; it is safe to repeat.
# It refuses a checkout whose backup files differ from the default branch's, and says how things stand if stopped.
# Each token is bound to a Secret it does not read: deleting the Secret ends the token.
set -euo pipefail
exec 3>&2 # finish can run while a command's own stderr is redirected
repo=${REPO:?the GitLab project the host job runs in, group/name}
api="projects/${repo//\//%2F}"
environment=backup-host
label=kbve.com/backup-credential=host
days=${BACKUP_CREDENTIAL_DAYS:-90}
server=${BACKUP_HOST_SERVER:?the cluster API URL the hosts reach, https://HOST:6443}
targets=${BACKUP_DATA_DIR:-$(dirname "$0")}/targets.json
desc='backup hosts, hourly'
cron='0 * * * *'
tz='UTC'

umask 077
dir=''
schedule=unread # none, creating, wrong, on
stored=unread   # none, earlier, storing, new, unsure, other
had=''          # what stored was before this run
earlier=alive   # ending, ended
made=''         # set once the cluster may hold a new credential
standing() {
    case $schedule/$stored in
        */none) echo 'Backups are OFF: GitLab holds no credential for them.' ;;
        on/new) echo 'Backups are ON: the hourly schedule is active and GitLab holds the new credential.' ;;
        on/earlier) echo 'Backups are ON if the earlier credential still works, which this run did not check. The hourly schedule is active.' ;;
        on/storing)
            if [ "$had" = none ]; then
                echo 'Backups are ON if GitLab took the new credential, and OFF if it did not.'
            else
                echo 'Backups are ON if GitLab took the new credential, or if the earlier one still works.'
            fi ;;
        on/unsure) echo 'Backups are ON if the credential GitLab holds still works, which this run could not tell. The hourly schedule is active.' ;;
        none/other) echo 'Backups are ON if the other run made the hourly schedule. There was none when this run looked.' ;;
        on/other) echo 'Backups are ON if the credential the other run stored works, which this run did not check. The hourly schedule is active.' ;;
        none/*) echo 'Backups are OFF: there is no hourly schedule yet.' ;;
        creating/*) echo 'Backups are ON if GitLab made the hourly schedule, and OFF if it did not.' ;;
        wrong/*) echo 'Backups may be OFF: the hourly schedule is not right.' ;;
        *) echo 'Backups are as they were: on or off was not read yet.' ;;
    esac
    case $stored in
        unread) echo 'Credential: whatever GitLab held before. Nothing was changed.' ;;
        none) echo 'Credential: GitLab holds none.' ;;
        earlier) echo 'Credential: the one GitLab held before this run. It was not changed.' ;;
        storing)
            if [ "$had" = none ]; then
                echo 'Credential: the new one, or none if GitLab did not take it.'
            else
                echo 'Credential: the new or the earlier one. It is not certain which; this run ended neither.'
            fi ;;
        unsure) echo 'Credential: this run stored the new one, but another run may have replaced or ended it.' ;;
        other) echo "Credential: the one another run stored. It may have ended this run's own." ;;
        new)
            echo 'Credential: the new one.'
            case $earlier in
                alive) echo 'Earlier ones, if any, still work.' ;;
                ending) echo 'Earlier ones are only partly ended.' ;;
                ended) echo 'Earlier ones have ended.' ;;
            esac ;;
    esac
    case $stored in none | earlier | other)
        [ -z "$made" ] || echo 'The cluster may keep a new credential that nothing uses; the next full run ends it.' ;;
    esac
    [ "$stored" = unread ] || echo 'If another install-host ran at the same time, this may have changed since.'
    echo 'Running this again is safe: moon run backup:install-host'
}
finish() {
    code=$?
    trap '' INT TERM HUP
    [ -z "$dir" ] || rm -rf "$dir"
    [ "$code" -eq 0 ] || printf '\nSTOPPED before the end.\n%s\n' "$(standing)" >&3
}
trap finish EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
dir=$(mktemp -d)
die() {
    echo "$*" >&2
    exit 1
}
say() { echo "$*" >&2; }
json='Content-Type: application/json'

# Every page of a GitLab list as one array. No answer at all is an error, not an empty list.
pages() { glab api --paginate "$api/$1" | jq -se 'if length == 0 then error("no answer") else add end | arrays'; }
new() { kubectl --kubeconfig "$dir/kubeconfig" "$@"; }

# Leaves $schedule none or on, or stops. Each list is read into a variable first: a failure
# inside a loop's own $(...) would pass for "no schedule", and a second one would be made.
read_schedule() {
    local list all ids one level id
    list=$(pages 'pipeline_schedules?per_page=100')
    list=$(jq -r '.[].id' <<< "$list")
    : > "$dir/found"
    for id in $list; do
        glab api "$api/pipeline_schedules/$id" | jq -ce 'objects' >> "$dir/found"
    done
    all=$(jq -s '.' "$dir/found")
    # Ours by name, and any other schedule that would also start the host jobs.
    ids=$(jq -r --arg d "$desc" --arg b "$branch" '.[]
        | select(.description == $d
            or (.active == true
                and (.ref == $b or .ref == "refs/heads/" + $b)
                and any((.variables // [])[]; .key == "BACKUP_HOST" and .value == "due" and .variable_type == "env_var")))
        | .id' <<< "$all")
    if [ -z "$ids" ]; then
        schedule=none
        return
    fi
    schedule=wrong
    [ "$(wc -l <<< "$ids")" -eq 1 ] ||
        die "several schedules start the backup host jobs (ids $(tr '\n' ' ' <<< "$ids")); keep one"
    one=$(jq -c --argjson id "$ids" '.[] | select(.id == $id)' <<< "$all")
    if ! jq -e --arg d "$desc" --arg b "$branch" --arg c "$cron" --arg z "$tz" '
        .description == $d
        and .active == true
        and (.ref == $b or .ref == "refs/heads/" + $b)
        and .cron == $c
        and .cron_timezone == $z
        and ((.variables // []) | length == 1
            and .[0].key == "BACKUP_HOST" and .[0].value == "due" and .[0].variable_type == "env_var")
    ' <<< "$one" >/dev/null; then
        say "schedule $ids is not '$desc': active on $branch, cron '$cron' $tz, only BACKUP_HOST=due. It has:"
        jq -c '{description, active, ref, cron, cron_timezone, variable_keys: [(.variables // [])[].key]}' <<< "$one" >&2
        exit 1
    fi
    schedule=on
    # A scheduled pipeline has its owner's rights, and the environment admits Maintainers.
    level=$(glab api "$api/members/all/$(jq -er '.owner.id' <<< "$one")" | jq -er '.access_level')
    if [ "$level" -lt 40 ]; then
        schedule=wrong
        die "schedule $ids belongs to someone below Maintainer; take ownership of it in GitLab"
    fi
}

# What this script and the backup tool are made of: the files that must be the default branch's.
used=(install-host.sh targets.json drives.json inventory.toml moon.yml Cargo.toml src)
check_checkout() {
    local here root ref differ edited fix
    here=$(cd "$(dirname "$0")" && pwd)
    root=$(git -C "$here" rev-parse --show-toplevel)
    ref=refs/remotes/origin/$branch
    git -C "$here" fetch --quiet --no-tags origin "+refs/heads/$branch:$ref" ||
        die "could not fetch origin/$branch, so this checkout cannot be compared with it. Check the network and your git login."
    differ=$(git -C "$here" diff --name-only "$ref" -- "${used[@]}")
    [ -n "$differ" ] || return 0
    edited=$(git -C "$here" diff --name-only HEAD -- "${used[@]}")
    if [ -z "$edited" ] && git -C "$here" merge-base --is-ancestor HEAD "$ref"; then
        fix="git -C $(printf %q "$root") pull --ff-only"
    else
        fix="git -C $(printf %q "$root") restore --source=origin/$branch --$(printf ' %q' $differ)
That discards this checkout's own changes to those files, and to no others."
    fi
    die "these files are not as on origin/$branch:
$differ
Fix them, then run this again:
$fix"
}

# Stops unless GitLab holds this run's credential: the variable's description ends with
# the name of the Secret its token is bound to.
still_ours() {
    local held
    held=$(glab api "$stored_url" </dev/null | jq -er '.description') || {
        stored=unsure
        die 'could not read back which credential GitLab holds. Nothing more was deleted.'
    }
    [[ $held == *" secret $anchor" ]] && return 0
    stored=other
    die 'another run stored its credential in GitLab. Nothing more was deleted. Run this again, alone, to put it right.'
}
secret_left() { kubectl -n "$ns" get secret "$1" --ignore-not-found -o name </dev/null; }

[[ $days =~ ^[0-9]+$ ]] && [ "$days" -ge 15 ] && [ "$days" -le 365 ] ||
    die "BACKUP_CREDENTIAL_DAYS is '$days'; use 15 to 365"

say '1/6 Reading what is there now'
branch=$(glab api "$api" | jq -er '.default_branch')
check_checkout
# The ServiceAccount, its namespace and the CI variable the host rows ask for: one of each. The
# rows are read only now, once the checkout is known to hold the default branch's.
access=$(jq -ce '[.targets[] | select(.runner == "BACKUP_RUNNER_HOST") | .access
    | {ns: .service_account_namespace, sa: .service_account, var: .token.ci_variable.name}] | unique
    | select(length == 1 and all(.[0][]; type == "string" and length > 0))' "$targets") ||
    die "the host rows in $targets must name one ServiceAccount, in one namespace, and one CI variable"
read -r ns sa var < <(jq -r '.[0] | "\(.ns) \(.sa) \(.var)"' <<< "$access")
stored_url="$api/variables/$var?filter%5Benvironment_scope%5D=$environment"
scopes=$(pages 'variables?per_page=100' | jq -c --arg k "$var" '[.[] | select(.key == $k) | .environment_scope]')
environments=$(pages 'environments?per_page=100' | jq -c '[.[].name]')
stored=earlier
[ "$scopes" != '[]' ] || stored=none
had=$stored
read_schedule
kubectl -n "$ns" get serviceaccount "$sa" -o name >/dev/null ||
    die "$ns/$sa is not in the cluster yet. Apply the RBAC that 'backup rbac' prints, or wait for it to sync, then run this again."

say '2/6 Making the new credential and trying it'
made=1
read -r anchor uid < <(
    jq -n --arg ns "$ns" --arg sa "$sa" --arg l "${label%%=*}" --arg v "${label#*=}" '{
        apiVersion: "v1", kind: "Secret", type: "Opaque",
        metadata: {generateName: ($sa + "-"), namespace: $ns,
            labels: {($l): $v, "app.kubernetes.io/part-of": "backup"}}
    }' | kubectl create -f - -o jsonpath='{.metadata.name} {.metadata.uid}{"\n"}'
)
[ -n "$anchor" ] && [ -n "$uid" ] || die 'the cluster did not name the new credential'
kubectl -n "$ns" create token "$sa" --duration "$((days * 24))h" \
    --bound-object-kind Secret --bound-object-name "$anchor" --bound-object-uid "$uid" > "$dir/token"
kubectl -n "$ns" get configmap kube-root-ca.crt -o jsonpath='{.data.ca\.crt}' > "$dir/ca"
[ -s "$dir/token" ] && [ -s "$dir/ca" ] || die 'the cluster gave no token or no CA'
# JSON can be masked because step 4 sends raw: true: GitLab then asks only for one line, no spaces, 8 or more characters.
jq -ncj --rawfile token "$dir/token" --rawfile ca "$dir/ca" --arg server "$server" --arg sa "$sa" --arg ns "$ns" '{
    apiVersion: "v1", kind: "Config", "current-context": $sa,
    clusters: [{name: "kbve", cluster: {server: $server, "certificate-authority-data": ($ca | @base64)}}],
    users: [{name: $sa, user: {token: ($token | rtrimstr("\n"))}}],
    contexts: [{name: $sa, context: {cluster: "kbve", user: $sa, namespace: $ns}}]
}' > "$dir/kubeconfig"
expires=$(jq -Rer 'split(".")[1] | gsub("-"; "+") | gsub("_"; "/")
    | . + ("=" * ((4 - length % 4) % 4)) | @base64d | fromjson | .exp | numbers' "$dir/token")
[ "$expires" -ge $(($(date +%s) + (days - 1) * 86400)) ] ||
    die "the cluster cut the token short: it ends $(jq -nr "$expires | todate"), not in $days days"

pods=$(jq -er '[.targets[] | select(.runner == "BACKUP_RUNNER_HOST") | .access.rules[]
    | select(.resources | index("pods/exec")) | .namespace + " " + .resource_names[]] | unique | .[]' "$targets")
while read -r pod_ns pod; do
    phase=$(new -n "$pod_ns" get pod "$pod" -o jsonpath='{.status.phase}' </dev/null) ||
        die "the new credential cannot read $pod_ns/$pod at $server"
    [ "$phase" = Running ] || die "$pod_ns/$pod is $phase, not Running"
    new auth can-i create "pods/$pod" --subresource=exec -n "$pod_ns" </dev/null >/dev/null ||
        die "the new credential may not copy from $pod_ns/$pod"
    if new auth can-i create pods --subresource=exec -n "$pod_ns" </dev/null >/dev/null 2>&1; then
        die "the new credential reaches every pod in $pod_ns, which is too much"
    fi
done <<< "$pods"
new auth can-i update services/pushgateway:9091 --subresource=proxy -n monitoring >/dev/null ||
    die 'the new credential may not report to the Pushgateway'

say "3/6 Setting up the GitLab environment $environment"
if ! jq -e --arg e "$environment" 'index($e)' <<< "$environments" >/dev/null; then
    glab api -X POST "$api/environments" -f "name=$environment" -f tier=other >/dev/null
fi
if ! protection=$(pages 'protected_environments?per_page=100' |
    jq -c --arg e "$environment" '[.[] | select(.name == $e)]'); then
    protection=unknown
elif [ "$protection" = '[]' ]; then
    jq -n --arg e "$environment" '{name: $e, deploy_access_levels: [{access_level: 40}]}' |
        glab api -X POST "$api/protected_environments" -H "$json" --input - >/dev/null || protection=unknown
elif ! jq -e 'all(.[]; (.required_approval_count // 0) == 0 and ((.approval_rules // []) | length) == 0)' \
    <<< "$protection" >/dev/null; then
    die "environment $environment waits for an approval, so no scheduled backup would start; remove that rule"
fi
[ "$protection" != unknown ] ||
    say "WARNING: $environment could not be protected. Only jobs that name it on a protected branch get the credential, whoever starts them."

say "4/6 Storing the credential for $environment only"
left=$(secret_left "$anchor")
if [ -z "$left" ]; then
    stored=other
    die "another run ended this run's credential before it was stored. Run this again, alone."
fi
stored=storing
if jq -e --arg e "$environment" 'index($e)' <<< "$scopes" >/dev/null; then
    call=(-X PUT "$stored_url")
else
    call=(-X POST "$api/variables")
fi
jq -n --rawfile value "$dir/kubeconfig" --arg key "$var" --arg scope "$environment" \
    --arg d "kubeconfig for SA $ns/$sa until $(jq -nr "$expires | todate") (tools/backup/install-host.sh) secret $anchor" '{
        key: $key, value: $value, environment_scope: $scope, description: $d,
        variable_type: "file", protected: true, masked: true, raw: true
    }' | glab api "${call[@]}" -H "$json" --input - >/dev/null || {
    # GitLab refuses a POST when another run has made the variable since step 1.
    [ "${call[1]}" = PUT ] || ! glab api "$stored_url" </dev/null >/dev/null 2>&1 || still_ours
    die 'GitLab did not confirm that it took the credential.'
}
stored=new
# Changes the Secret's version once it is stored, so a run that listed it before cannot delete it.
kubectl -n "$ns" annotate secret "$anchor" kbve.com/backup-stored=true >/dev/null || {
    still_ours
    stored=unsure
    left=$(secret_left "$anchor")
    if [ -z "$left" ]; then
        say 'Another run ended this credential as it was being stored. Starting over with a new one.'
        rm -rf "$dir"
        exec "$BASH" "$0"
    fi
    die "this run's credential could not be marked as stored. Nothing more was deleted. Run this again, alone."
}
while read -r scope; do
    [ "$scope" = "$environment" ] || [ -z "$scope" ] && continue
    still_ours
    glab api -X DELETE "$api/variables/$var?filter%5Benvironment_scope%5D=$(jq -rn --arg s "$scope" '$s | @uri')" \
        </dev/null >/dev/null
    say "    removed the $var that scope '$scope' received"
done < <(jq -r '.[]' <<< "$scopes")

say '5/6 Ending every earlier credential'
running=$(pages 'jobs?per_page=100&scope%5B%5D=running&scope%5B%5D=canceling' |
    jq -r '.[] | select(.name | startswith("backup-host-")) | .web_url')
[ -z "$running" ] || die "a backup is running and may be using an earlier credential: $running
Run this again when it has finished."
# Listed before still_ours reads GitLab, and deleted only at the listed version: a Secret
# another run stores in between has a new version, so its deletion fails.
kubectl -n "$ns" get secrets -l "$label" -o json |
    jq -r --arg keep "$anchor" '.items[].metadata | select(.name != $keep) | "\(.name) \(.resourceVersion)"' > "$dir/old"
still_ours
earlier=ending
while read -r old version; do
    still_ours
    jq -n --arg v "$version" '{apiVersion: "v1", kind: "DeleteOptions", preconditions: {resourceVersion: $v}}' |
        kubectl delete --raw "/api/v1/namespaces/$ns/secrets/$old" -f - >/dev/null || {
        still_ours
        left=$(secret_left "$old")
        [ -z "$left" ] || die "could not end the earlier credential $old. Another run may be under way."
    }
    say "    ended $old"
done < "$dir/old"
still_ours
kubectl -n "$ns" delete --ignore-not-found serviceaccount/backup-host secret/backup-host-token >&2
earlier=ended

say '6/6 Checking the hourly schedule'
if [ "$schedule" = none ]; then
    read_schedule # again, since another run may have made it by now
fi
if [ "$schedule" = none ]; then
    schedule=creating
    glab schedule create -R "$repo" --ref "$branch" --cron "$cron" --cronTimeZone "$tz" \
        --description "$desc" --variable BACKUP_HOST:due
    schedule=on
fi

still_ours
say "
Done. Backups are scheduled hourly on $branch. The credential ends $(jq -nr "$expires | todate"); an alert
starts 14 days before, and running this again replaces it. The next hourly backup-host job proves the setup."
