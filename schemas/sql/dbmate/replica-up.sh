#!/usr/bin/env bash
#
# replica-up.sh -- leaves a fresh replica with every migration applied on
# localhost:<port>, for tests outside this folder that need a database.
#
# Usage: replica-up.sh <name> <port>
set -euo pipefail
: "${1:?usage: replica-up.sh <name> <port>}"
: "${2:?usage: replica-up.sh <name> <port>}"
cd "$(dirname "$0")"
. ./replica.sh

down "$1"
render
start "$1" "$2"
ready "$1"
migrate "$1" "$2" migrations
echo "$1: $(ls migrations/*.sql | wc -l | tr -d ' ') migrations applied, on port $2"
