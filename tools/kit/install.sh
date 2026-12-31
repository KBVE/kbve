#!/bin/sh
# The packed kit into the game, which reads exactly these two files.
# KIT_INSTALL_DIR names another folder for them. Without it they go to the
# game's assets/kit, and the game has to be in the tree already: nothing here
# creates it.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
dest="${KIT_INSTALL_DIR:-$here/../../apps/rareicon/game/assets/kit}"
if [ -z "${KIT_INSTALL_DIR:-}" ] && [ ! -d "$(dirname "$dest")" ]; then
  echo "install: $(dirname "$dest") does not exist, so the game is not in this tree; set KIT_INSTALL_DIR to install elsewhere" >&2
  exit 1
fi
mkdir -p "$dest"
cp "$here/out/kit.png" "$here/out/kit.kit" "$dest/"
echo "installed $(cd "$dest" && pwd)/kit.png and kit.kit"
