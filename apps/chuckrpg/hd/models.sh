#!/bin/sh
# Puts the game's models where Godot takes them in from; nothing where they are not checked out.
set -eu
cd "$(dirname "$0")"
from=../game/public/models
mkdir -p godot/models
for name in character fights rolls skeleton wolf horse; do
	if [ "$(head -c 4 "$from/$name.glb")" != glTF ]; then
		echo "models: $name.glb is an LFS pointer, so everyone is a plain body"
		rm -f godot/models/*
		exit 0
	fi
	cmp -s "$from/$name.glb" "godot/models/$name.glb" || cp "$from/$name.glb" godot/models/
done
