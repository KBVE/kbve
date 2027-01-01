#!/bin/sh
# A player in a window: [--server=ws://host:port/ws] [--name=who]
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/import.sh"
# With vsync macOS freezes a window that another one covers, and its player with it.
exec "$(sh "$here/../../godot/find.sh")" --disable-vsync --max-fps 120 --path "$here/game" -- "$@"
