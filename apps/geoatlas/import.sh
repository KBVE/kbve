#!/bin/sh
# Imports the project. Godot 4.8 crashes on exit when it first meets an
# extension during a scan, so a fresh checkout names ours beforehand.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$here/app/.godot"
[ -f "$here/app/.godot/extension_list.cfg" ] || echo 'res://geoatlas.gdextension' >"$here/app/.godot/extension_list.cfg"
exec "$(sh "$here/../../godot/find.sh")" --headless --path "$here/app" --import
