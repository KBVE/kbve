#!/bin/sh
# Checks the manifests against what each project doc declares about them.
#
# A doc's `version:` already drives the image tag. Its `ports:` and
# `ssh_host_key:` are the record for the rest of what a caller meets: a port
# opened or closed in the Service and never written down is how a board kept
# answering on 23 while its doc said nothing, until CERT-Bund said it for us.
#
# For every docs/project/*.mdx that declares them:
#   ports         the Service in service_yaml exposes exactly these, and
#                 deployment_yaml opens every target_port
#   ssh_host_key  deployment_yaml passes it as SSH_HOST_KEY_FINGERPRINT, which
#                 the process compares with the key it actually loaded
# and every version_toml and version_target a doc names is in the tree, each
# version_toml at the doc's version or a build of it (17.12.0 for 17.12.0.001-2).
#
# POSIX sh and awk, like check-drift.sh, so it runs in a bare alpine. It reads
# the repo's own Prettier-formatted YAML, not YAML at large, and a block it
# cannot read is a failure rather than a pass.
set -eu

# Resolve relative opt-ins from the caller's directory, before entering checkout.
manifest_root=
if [ "${VERSION_SYNC_MANIFEST_ROOT+x}" = x ]; then
    if [ -z "$VERSION_SYNC_MANIFEST_ROOT" ]; then
        echo 'check-manifests: VERSION_SYNC_MANIFEST_ROOT is empty' >&2
        exit 1
    fi
    if [ ! -d "$VERSION_SYNC_MANIFEST_ROOT" ]; then
        echo 'check-manifests: VERSION_SYNC_MANIFEST_ROOT must be an existing directory' >&2
        exit 1
    fi
    manifest_root=$(CDPATH='' cd -- "$VERSION_SYNC_MANIFEST_ROOT" 2>/dev/null && pwd) || {
        echo 'check-manifests: VERSION_SYNC_MANIFEST_ROOT cannot be accessed' >&2
        exit 1
    }
    if [ ! -d "$manifest_root/kube" ]; then
        echo 'check-manifests: VERSION_SYNC_MANIFEST_ROOT must contain a kube/ directory' >&2
        exit 1
    fi
fi

root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$root"

source_path() {
    case $1 in
        kube/*)
            if [ -n "$manifest_root" ]; then
                printf '%s\n' "$manifest_root/$1"
            else
                printf '%s\n' "$1"
            fi
            ;;
        *) printf '%s\n' "$1" ;;
    esac
}

fail=0
checked=0

frontmatter() { awk 'NR == 1 && /^---$/ { on = 1; next } on && /^---$/ { exit } on' "$1"; }

# A top-level scalar from frontmatter, unquoted.
scalar() {
    printf '%s\n' "$1" | sed -n "s/^$2:[[:space:]]*//p" | head -1 | sed 's/^["'\'']//; s/["'\'']$//'
}

# "version_toml version" for the doc and each of its parts that names one.
versioned() {
    awk '
        function val(s) { sub(/^[^:]*:[[:space:]]*/, "", s); sub(/[[:space:]]*$/, "", s); sub(/^["'\'']/, "", s); sub(/["'\'']$/, "", s); return s }
        function flush() { if (toml != "") printf "%s\t%s\n", toml, ver; toml = ver = "" }
        /^[^ ]/ || /^    - / { flush() }
        /^[^ ]/ { part = 0 }
        /^    - / { part = 1 }
        /^version:/ { topver = val($0) }
        /^version_toml:/ { toptoml = val($0) }
        part && /^(    - |      )version:/ { ver = val($0) }
        part && /^(    - |      )version_toml:/ { toml = val($0) }
        END { flush(); toml = toptoml; ver = topver; flush() }
    '
}

# The list under a `ports:` key as "name port target protocol" lines, sorted.
# $2 is the key spelling of the target port: target_port in a doc, targetPort
# in a Service. With service=1 only ports inside a `kind: Service` count.
ports_of() {
    awk -v tkey="$2" -v service="$3" '
        function indent(s) { match(s, /^ */); return RLENGTH }
        function flush() {
            if (name != "" || port != "") print name, port, target, tolower(proto)
            name = port = target = proto = ""
        }
        function val(s) { sub(/^[^:]*:[[:space:]]*/, "", s); gsub(/["'\'' ]/, "", s); return s }
        /^---/ { kind = ""; if (on) { flush(); on = 0 } next }
        /^kind:/ { kind = val($0) }
        on && NF && indent($0) <= base { flush(); on = 0 }
        !on && /^[[:space:]]*ports:[[:space:]]*$/ && (!service || kind == "Service") {
            on = 1; base = indent($0); next
        }
        on {
            line = $0; sub(/^[[:space:]]*(-[[:space:]]*)?/, "", line)
            if ($0 ~ /^[[:space:]]*-/) flush()
            if (line ~ /^name:/) name = val(line)
            else if (line ~ /^port:/) port = val(line)
            else if (line ~ ("^" tkey ":")) target = val(line)
            else if (line ~ /^protocol:/) proto = val(line)
        }
        END { if (on) flush() }
    ' "$1" | sort
}

report() { printf '%-6s %-24s %s\n' "$1" "$2" "$3" >&2; }

for doc in docs/project/*.mdx; do
    fm=$(frontmatter "$doc")
    if [ -n "$manifest_root" ]; then
        if ! printf '%s\n' "$fm" |
            sed -nE 's/^[[:space:]]*(-[[:space:]]+)?(version_toml|version_target|service_yaml|deployment_yaml):[[:space:]]*//p' |
            sed 's/[[:space:]]*$//; s/^["'\'']//; s/["'\'']$//' | {
            bad=0
            while IFS= read -r reference; do
                case $reference in
                    kube/*)
                        normalized=$(printf '%s\n' "$reference" | tr '\134' '/')
                        case "/$normalized/" in
                            */../*)
                                report FAIL "$(basename "$doc" .mdx)" 'opted-in kube reference contains traversal'
                                bad=1
                                ;;
                        esac
                        ;;
                esac
            done
            exit "$bad"
        }; then
            fail=1
            continue
        fi
    fi
    printf '%s\n' "$fm" | sed -nE 's/^[[:space:]]*(-[[:space:]]+)?(version_toml|version_target):[[:space:]]*//p' |
        sed 's/[[:space:]]*$//; s/^["'\'']//; s/["'\'']$//' | {
        bad=0
        while IFS= read -r path; do
            if [ ! -e "$(source_path "$path")" ]; then
                report FAIL "$(basename "$doc" .mdx)" "names $path, which is not in the tree"
                bad=1
            fi
        done
        exit "$bad"
    } || fail=1
    printf '%s\n' "$fm" | versioned | {
        bad=0
        while IFS="$(printf '\t')" read -r toml ver; do
            source=$(source_path "$toml")
            [ -f "$source" ] || continue
            have=$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]*)".*/\1/p' "$source" | head -1)
            case $have in
                "$ver" | "$ver".* | "$ver"-*) ;;
                *)
                    report DRIFT "$(basename "$doc" .mdx)" "says ${ver:-no version}, $toml says $have"
                    bad=1
                    ;;
            esac
        done
        exit "$bad"
    } || fail=1
    if [ -n "$manifest_root" ]; then
        for field in service_yaml deployment_yaml; do
            reference=$(scalar "$fm" "$field")
            if [ -n "$reference" ] && [ ! -f "$(source_path "$reference")" ]; then
                report FAIL "$(basename "$doc" .mdx)" "$field '$reference' is missing"
                fail=1
            fi
        done
    fi
    printf '%s\n' "$fm" | grep -qE '^(ports|ssh_host_key):' || continue
    checked=$((checked + 1))
    app=$(basename "$doc" .mdx)
    deployment=$(scalar "$fm" deployment_yaml)
    deployment_source=$(source_path "$deployment")
    if printf '%s\n' "$fm" | grep -q '^ports:'; then
        service=$(scalar "$fm" service_yaml)
        service_source=$(source_path "$service")
        want=$(printf '%s\n' "$fm" | ports_of /dev/stdin target_port 0)
        if [ -z "$want" ]; then
            report FAIL "$app" "declares ports: but none could be read"
            fail=1
        elif [ -z "$service" ] || [ ! -f "$service_source" ]; then
            report FAIL "$app" "declares ports: but service_yaml '${service}' is missing"
            fail=1
        else
            have=$(ports_of "$service_source" targetPort 1)
            if [ "$want" != "$have" ]; then
                report DRIFT "$app" "$service ports differ from the doc"
                printf '  doc:     %s\n' $(printf '%s\n' "$want" | tr ' ' ':') >&2
                printf '  service: %s\n' $(printf '%s\n' "$have" | tr ' ' ':') >&2
                fail=1
            else
                printf 'ok     %-24s %s ports match %s\n' "$app" "$(printf '%s\n' "$want" | wc -l | tr -d ' ')" "$service"
            fi
            if [ -n "$deployment" ] && [ -f "$deployment_source" ]; then
                for target in $(printf '%s\n' "$want" | awk '{ print $3 }'); do
                    if ! grep -qE "containerPort:[[:space:]]*$target\$" "$deployment_source"; then
                        report DRIFT "$app" "$deployment opens no containerPort $target"
                        fail=1
                    fi
                done
            fi
        fi
    fi

    key=$(scalar "$fm" ssh_host_key)
    if [ -n "$key" ]; then
        if [ -n "$manifest_root" ] && [ -n "$deployment" ] && [ ! -f "$deployment_source" ]; then
            continue
        fi
        served=$(awk '
            /-[[:space:]]*name:[[:space:]]*SSH_HOST_KEY_FINGERPRINT[[:space:]]*$/ { hit = 1; next }
            hit && /value:/ { sub(/^[^:]*:[[:space:]]*/, ""); gsub(/["'\'' ]/, ""); print; exit }
            hit && /-[[:space:]]*name:/ { exit }
        ' "${deployment_source:-/dev/null}")
        if [ "$served" != "$key" ]; then
            report DRIFT "$app" "SSH_HOST_KEY_FINGERPRINT in ${deployment:-no deployment_yaml} is '${served}', doc says $key"
            fail=1
        else
            printf 'ok     %-24s ssh host key matches %s\n' "$app" "$deployment"
        fi
    fi
done

[ "$checked" -gt 0 ] || printf 'no project doc declares ports or ssh_host_key\n'
exit "$fail"
