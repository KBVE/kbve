#!/usr/bin/env bash
set -euo pipefail

hook_name="${1:-}"
hook_dir="$(cd "$(dirname "$0")" && pwd)"

case "$hook_name" in
    session-start) exec "$hook_dir/session-start" ;;
    *) echo "unknown kbve-agent-issues hook: $hook_name" >&2; exit 1 ;;
esac
