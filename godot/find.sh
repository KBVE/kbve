#!/bin/sh
# Prints the path of a Godot 4.8. proto cannot pin it: it wants 4.8.0, and the release is 4.8.
here=$(cd "$(dirname "$0")" && pwd)
for g in "${GODOT:-}" "$(cat "$here/.path" 2>/dev/null)" "$(command -v godot)" /Applications/Godot.app/Contents/MacOS/Godot; do
    [ -n "$g" ] && [ -x "$g" ] || continue
    case $("$g" --version 2>/dev/null) in
    4.8.*) echo "$g"; exit 0 ;;
    esac
done
echo "no Godot 4.8 found: set GODOT, or write its path to godot/.path" >&2
exit 1
