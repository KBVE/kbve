#!/usr/bin/env bash
# Logs steamcmd in here, then puts that one account's login into the
# STEAM_LOGIN_ENV_CONFIG_VDF GitHub environment secret.
#
# Usage: moon run steam:login [-- <account>]
#
# The account is the argument or STEAM_BUILDER_USER; there is no default.
# `--check` tests the login already saved here and changes nothing. No value is
# ever printed: gh reads it from stdin and encrypts it before it leaves here.
#
# Configure the steam-login environment's deployment branch rule first. Do not
# create same-named secrets at repository or organization scope.
# The repository is STEAM_SECRET_REPO=<owner/name>, else the origin remote's.
set -euo pipefail

die() { echo "login.sh: $*" >&2; exit 1; }

check=
[ "${1:-}" = --check ] && { check=1; shift; }
account=${1:-${STEAM_BUILDER_USER:-}}
[ -n "$account" ] || die "no account; pass it as an argument or set STEAM_BUILDER_USER"
if [ -z "$check" ]; then
    [ -z "${STEAM_SECRET_ENV:-}" ] || [ "$STEAM_SECRET_ENV" = steam-login ] ||
        die "STEAM_SECRET_ENV must be steam-login"
    command -v gh >/dev/null || die "gh is not installed, and it sets the secret"
    repo=${STEAM_SECRET_REPO:-}
    [ -n "$repo" ] ||
        repo=$(git -C "$(dirname "$0")" remote get-url origin 2>/dev/null | sed -E 's#^.*[:/]([^/:]+/[^/]+)$#\1#; s#\.git$##' || true)
    [[ $repo =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] ||
        die "no <owner/name> repository: set STEAM_SECRET_REPO, or give this checkout a GitHub origin remote"
fi
case "$(uname)" in
    Darwin) data='Library/Application Support/Steam' ;;
    *) data='.local/share/Steam' ;;
esac
config="$HOME/$data/config/config.vdf"
# Asks for the password and Steam Guard code only when no login is saved.
[ -n "$check" ] || steamcmd +login "$account" +quit
[ -f "$config" ] || { echo "login.sh: no $config; log steamcmd in first" >&2; exit 1; }

umask 077
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/$data/config"

python3 -I - "$config" "$account" "$tmp/$data/config/config.vdf" <<'PY'
import re, sys, zlib

source, account, out = sys.argv[1:]
tokens = re.findall(r'"((?:[^"\\]|\\.)*)"|([{}])', open(source, encoding="utf-8").read())


def parse(i):
    node = {}
    while i < len(tokens):
        key, brace = tokens[i]
        if brace == "}":
            return node, i + 1
        value, brace = tokens[i + 1]
        if brace == "{":
            node[key], i = parse(i + 2)
        else:
            node[key], i = value, i + 2
    return node, i


def dump(node, depth=0):
    pad = "\t" * depth
    for key, value in node.items():
        if isinstance(value, dict):
            yield f'{pad}"{key}"\n{pad}{{\n'
            yield from dump(value, depth + 1)
            yield f"{pad}}}\n"
        else:
            yield f'{pad}"{key}"\t\t"{value}"\n'


store = parse(0)[0]["InstallConfigStore"]
steam = store["Software"]["Valve"]["Steam"]
# steamcmd files a login under the crc32 of its account name, then a 1.
key = f"{zlib.crc32(account.encode()):x}1"
login = steam.get("ConnectCache", {}).get(key)
if not login or account not in steam.get("Accounts", {}):
    sys.exit(f"login.sh: no saved login for {account}; run steamcmd +login {account} +quit")
# Without MTBF beside it, steamcmd does not see the saved login.
if "MTBF" not in steam:
    sys.exit("login.sh: config.vdf has no MTBF, and the login does not work without it")
kept = {
    "Software": {"Valve": {"Steam": {
        "MTBF": steam["MTBF"],
        "Accounts": {account: steam["Accounts"][account]},
        "ConnectCache": {key: login},
    }}},
}
machine = store.get("Authentication", {}).get("RememberedMachineID", {}).get(key)
if machine:
    kept["Authentication"] = {"RememberedMachineID": {key: machine}}
text = "".join(dump({"InstallConfigStore": kept}))
open(out, "w", encoding="utf-8").write(text)
size = (len(text.encode()) + 2) // 3 * 4
print(f"login.sh: {account}'s login only, {size} characters as base64, machine id {'kept' if machine else 'missing'}")
if size > 49152:
    sys.exit("login.sh: over the 48 KB a GitHub secret holds")
PY
base64 < "$tmp/$data/config/config.vdf" | tr -d '\n' > "$tmp/value"
echo "==> logging in with the trimmed copy alone"
HOME=$tmp steamcmd +@ShutdownOnFailedCommand 1 +@NoPromptForPassword 1 +login "$account" +quit > "$tmp/log" 2>&1 </dev/null ||
    { echo "login.sh: steamcmd refused the trimmed login; CI is unchanged" >&2; tail -n 15 "$tmp/log" >&2; exit 1; }
grep -iE 'logging in user|expires' "$tmp/log" || true
[ -z "$check" ] || { echo "==> login works; CI is unchanged (--check)"; exit 0; }

put() {
    gh secret set "$1" --repo "$repo" --env steam-login > "$tmp/answer" 2>&1 ||
        { echo "login.sh: GitHub refused the update" >&2; cat "$tmp/answer" >&2; exit 1; }
    echo "==> $1 set on $repo, environment steam-login"
}
put STEAM_LOGIN_ENV_CONFIG_VDF < "$tmp/value"
printf '%s' "$account" | put STEAM_LOGIN_ENV_USERNAME

key=${STEAM_WEB_API_KEY:-}
if [ -z "$key" ] && [ -t 0 ]; then
    read -r -s -p "Steamworks publisher key, or Enter to leave it as it is: " key
    echo
fi
key=$(printf '%s' "$key" | tr -d '[:space:]')
if [ -n "$key" ]; then
    [[ $key =~ ^[0-9A-Fa-f]{32}$ ]] || die "a publisher key is 32 hex characters; the login is set, the key is not"
    printf '%s' "$key" | put STEAM_LOGIN_ENV_WEB_API_KEY
fi
