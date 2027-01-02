#!/usr/bin/env bash
# Uploads dist/steam/<platform>/ to Steam as one build, through steamcmd.
#
# Usage: bash apps/rareicon/game/steam/upload.sh [--render] [linux] [windows] [macos]
#
# With no platform named, every dist/steam/<platform>/ that exists goes up.
# `--render` writes the VDFs to dist/steam/vdf/ and stops, with no login.
#
# Env:
#   STEAM_APP_ID          the app the build belongs to. Defaults to the demo,
#                         3791950; it and the main app 2238370, which the beta
#                         keys grant, know their own depots.
#   STEAM_DEPOT_LINUX     depot id per platform uploaded
#   STEAM_DEPOT_WINDOWS
#   STEAM_DEPOT_MACOS
#   STEAM_PARTIAL         `1` uploads fewer than all three platforms. A depot
#                         left out keeps whatever build it last had, which for
#                         the demo is the Unreal client.
#   STEAM_BRANCH          set the build live on this branch. Unset: nowhere.
#                         `default` goes through the Partner Web API, since
#                         steamcmd may not set it, and needs STEAM_WEB_API_KEY.
#   STEAM_WEB_API_KEY     the publisher key, for setting `default` live.
#   STEAM_PREVIEW         `1` asks steamcmd to scan and report without uploading.
#   STEAM_BUILDER_USER    the builder account steamcmd logs in as
#   STEAM_CONFIG_VDF      base64 of a logged-in steamcmd's config/config.vdf.
#                         Unset: steamcmd's own cached login, or its prompt.
#   STEAM_HOME            where to write that config.vdf, if not found.
#   STEAMCMD              the steamcmd binary. Defaults to the one on PATH.
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
here="$root/apps/rareicon/game/steam"
dist="$root/dist/steam"
vdf="$dist/vdf"

die() { echo "upload.sh: $*" >&2; exit 1; }

render_only=
platforms=()
for arg in "$@"; do
    case "$arg" in
        --render) render_only=1 ;;
        linux | windows | macos) platforms+=("$arg") ;;
        *) die "unknown argument: $arg" ;;
    esac
done
if [ ${#platforms[@]} -eq 0 ]; then
    for p in linux windows macos; do
        [ -d "$dist/$p" ] && platforms+=("$p")
    done
fi
[ ${#platforms[@]} -gt 0 ] || die "nothing in $dist to upload; build it with dist.sh first"

if [ ${#platforms[@]} -lt 3 ] && [ "${STEAM_PARTIAL:-0}" != 1 ]; then
    die "only ${platforms[*]} in $dist: a build missing a platform leaves that depot on an older client (STEAM_PARTIAL=1 to mean it)"
fi

: "${STEAM_APP_ID:=3791950}"
case "$STEAM_APP_ID" in
    3791950) : "${STEAM_DEPOT_WINDOWS:=3791951}" "${STEAM_DEPOT_LINUX:=3791952}" "${STEAM_DEPOT_MACOS:=3791953}" ;;
    # Numbered the other way round from the demo's.
    2238370) : "${STEAM_DEPOT_WINDOWS:=2238371}" "${STEAM_DEPOT_LINUX:=2238373}" "${STEAM_DEPOT_MACOS:=2238372}" ;;
esac

numeric() { [[ "$2" =~ ^[0-9]+$ ]] || die "$1 is unset or not a number"; }
numeric STEAM_APP_ID "${STEAM_APP_ID:-}"

version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$root/apps/rareicon/game/version.toml")
sha=${GITHUB_SHA:-$(git -C "$root" rev-parse HEAD 2>/dev/null || true)}
sha=${sha:0:9}
desc="rareicon $version${sha:+ $sha} (${platforms[*]})"
preview=0
[ "${STEAM_PREVIEW:-0}" = 1 ] && preview=1
branch=${STEAM_BRANCH:-}
[[ "$branch" =~ ^[A-Za-z0-9_.-]*$ ]] || die "STEAM_BRANCH has characters a branch name cannot"
promote=
case "$branch" in
    default | public)
        [ -n "$render_only" ] || [ -n "${STEAM_WEB_API_KEY:-}" ] ||
            die "setting $branch live needs STEAM_WEB_API_KEY"
        promote=1
        branch=
        ;;
esac

fill() {
    local line
    while IFS= read -r line; do
        line=${line//@STEAM_APP_ID@/$STEAM_APP_ID}
        line=${line//@STEAM_DEPOT_LINUX@/${STEAM_DEPOT_LINUX:-}}
        line=${line//@STEAM_DEPOT_WINDOWS@/${STEAM_DEPOT_WINDOWS:-}}
        line=${line//@STEAM_DEPOT_MACOS@/${STEAM_DEPOT_MACOS:-}}
        line=${line//@DESC@/$desc}
        line=${line//@PREVIEW@/$preview}
        case "$line" in
            *@SETLIVE@*)
                if [ -n "$branch" ]; then
                    printf '%s"SetLive" "%s"\n' "${line%%@SETLIVE@*}" "$branch"
                fi
                ;;
            *@DEPOTS@*)
                local indent=${line%%@DEPOTS@*} p id
                for p in "${platforms[@]}"; do
                    id=STEAM_DEPOT_$(echo "$p" | tr 'a-z' 'A-Z')
                    printf '%s"%s" "depot_%s.vdf"\n' "$indent" "${!id}" "$p"
                done
                ;;
            *) printf '%s\n' "$line" ;;
        esac
    done < "$1"
}

rm -rf "$vdf"
mkdir -p "$vdf" "$dist/output"
for p in "${platforms[@]}"; do
    id=STEAM_DEPOT_$(echo "$p" | tr 'a-z' 'A-Z')
    numeric "$id" "${!id:-}"
    [ -n "$(ls -A "$dist/$p" 2>/dev/null)" ] || die "$dist/$p is empty or missing"
    fill "$here/depot_$p.vdf" > "$vdf/depot_$p.vdf"
done
fill "$here/app_build.vdf" > "$vdf/app_build.vdf"

for p in linux windows macos; do
    case " ${platforms[*]} " in
        *" $p "*) ;;
        *) echo "upload.sh: this build carries no $p depot" >&2 ;;
    esac
done
echo "==> $desc -> app $STEAM_APP_ID${branch:+, live on $branch}"

if [ -n "$render_only" ]; then
    for f in "$vdf"/*.vdf; do
        echo "--- $f"
        cat "$f"
    done
    exit 0
fi

[ -n "${STEAM_BUILDER_USER:-}" ] || die "STEAM_BUILDER_USER is unset"
steamcmd=${STEAMCMD:-steamcmd}
command -v "$steamcmd" >/dev/null 2>&1 || die "$steamcmd is not on PATH"

prompt=1
if [ -n "${STEAM_CONFIG_VDF:-}" ]; then
    # Steam Guard is satisfied by the login a config.vdf already carries; where
    # steamcmd keeps it differs by install, so every known home gets a copy.
    "$steamcmd" +quit >/dev/null 2>&1 || true
    homes=("${STEAM_HOME:-}" "$HOME/Steam" "$HOME/.steam/steam" "$HOME/.local/share/Steam" "$HOME/.local/share/Steam/steamcmd")
    wrote=
    for h in "${homes[@]}"; do
        [ -n "$h" ] && [ -d "$h" ] || continue
        mkdir -p "$h/config"
        printf '%s' "$STEAM_CONFIG_VDF" | base64 -d > "$h/config/config.vdf"
        chmod 600 "$h/config/config.vdf"
        wrote=1
    done
    [ -n "$wrote" ] || die "no steamcmd home found to write config.vdf into; set STEAM_HOME"
    prompt=0
fi
[ -n "${CI:-}" ] && prompt=0

log="$dist/output/steamcmd.log"
"$steamcmd" \
    +@ShutdownOnFailedCommand 1 \
    +@NoPromptForPassword "$((1 - prompt))" \
    +login "$STEAM_BUILDER_USER" \
    +run_app_build "$vdf/app_build.vdf" \
    +quit | tee "$log"

if [ "$preview" = 1 ]; then
    echo "==> app $STEAM_APP_ID: preview only, nothing was uploaded"
    exit 0
fi

build=$(grep -o 'BuildID [0-9]*' "$log" | tail -n 1 | tr -dc 0-9)
[ -n "$build" ] || die "steamcmd reported no BuildID"
echo "==> app $STEAM_APP_ID build $build"
[ -n "$promote" ] || exit 0

answer=$(curl -fsS -X POST https://partner.steam-api.com/ISteamApps/SetAppBuildLive/v2/ \
    --data-urlencode "key=$STEAM_WEB_API_KEY" \
    --data-urlencode "appid=$STEAM_APP_ID" \
    --data-urlencode "buildid=$build" \
    --data-urlencode "betakey=" \
    --data-urlencode "description=$desc") || die "SetAppBuildLive refused the request"
# EResult 1 is OK; some answers spell it.
case "$answer" in
    *'"result":1'* | *'"result":"OK"'*) echo "==> build $build is live on default" ;;
    *) die "SetAppBuildLive did not set build $build live: $answer" ;;
esac
