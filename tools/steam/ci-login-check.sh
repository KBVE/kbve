#!/usr/bin/env bash
# Logs in to Steam with the login CI holds and fails once Steam refuses it or
# warns that it is expiring. Uploads nothing.
#
# Env: STEAM_BUILDER_USER, STEAM_CONFIG_VDF (base64 config.vdf), STEAMCMD,
# STEAM_RETRY_SECONDS (60).
set -euo pipefail

die() { echo "ci-login-check.sh: $*" >&2; exit 1; }
[ -n "${STEAM_BUILDER_USER:-}" ] || die "STEAM_BUILDER_USER is unset"
[ -n "${STEAM_CONFIG_VDF:-}" ] || die "STEAM_CONFIG_VDF is unset"
# It overwrites config.vdf, which on a workstation is someone's own login.
[ -n "${CI:-}" ] || die "only for CI; here, run: moon run steam:login-check"
steamcmd=${STEAMCMD:-steamcmd}
renew="run 'moon run steam:login' on the Mac to renew it"

umask 077
log=$(mktemp)
trap 'rm -f "$log"' EXIT

# The first run makes steamcmd's home; where that is differs by install.
"$steamcmd" +quit >/dev/null 2>&1 || true
wrote=
for h in "$HOME/Steam" "$HOME/.steam/steam" "$HOME/.local/share/Steam" "$HOME/.local/share/Steam/steamcmd"; do
    [ -d "$h" ] || continue
    mkdir -p "$h/config"
    printf '%s' "$STEAM_CONFIG_VDF" | base64 -d > "$h/config/config.vdf"
    wrote=1
done
[ -n "$wrote" ] || die "no steamcmd home found to write config.vdf into"

login() {
    "$steamcmd" +@ShutdownOnFailedCommand 1 +@NoPromptForPassword 1 \
        +login "$STEAM_BUILDER_USER" +quit > "$log" 2>&1 </dev/null
}
# One more try, so a Steam outage of a minute is not reported as a dead login.
if ! login; then
    sleep "${STEAM_RETRY_SECONDS:-60}"
    login || { tail -n 15 "$log" >&2; die "Steam refused the login, so releases cannot upload; if Steam is up, $renew"; }
fi

expiry=$(sed -n 's/.*[Ll]ogin token expires at \(.*[0-9]\).*/\1/p' "$log" | head -n 1)
[ -z "$expiry" ] || die "the Steam login expires at $expiry; $renew"
echo "==> Steam accepts the login and gives no expiry warning"
