#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../src-tauri"

missing=()
for tool in tmux zsh lsof; do command -v "$tool" >/dev/null || missing+=("$tool"); done
if [ ${#missing[@]} -gt 0 ]; then
	if [ "${CI:-}" != true ]; then
		echo "install ${missing[*]} first" >&2
		exit 1
	fi
	sudo apt-get update -qq
	sudo apt-get install -y -qq --no-install-recommends "${missing[@]}" >/dev/null
fi

cargo test --locked -p kbve-desktop-core -p kbve-handy
