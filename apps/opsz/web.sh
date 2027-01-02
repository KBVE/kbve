#!/bin/sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
NIGHTLY=${NIGHTLY:-nightly-2026-12-24}
EMSCRIPTEN=6.0.12
GODOT=$(sh "$root/godot/find.sh")

for art in pieces gaits; do
	if [ "${OPSZ_STAND_INS:-}" != 1 ] && head -c 23 "$here/figure/src/$art.bin" | grep -q '^version https://git-lfs'; then
		echo "$art.bin is an LFS pointer: pull it, or set OPSZ_STAND_INS=1 for a build that is not shipped" >&2
		exit 1
	fi
done
case $(emcc --version 2>/dev/null | head -1) in
*" $EMSCRIPTEN "*) ;;
*) echo "Godot 4.8 needs Emscripten $EMSCRIPTEN on PATH" >&2; exit 1 ;;
esac

cd "$root"
RUSTFLAGS="-C link-args=-pthread -C target-feature=+atomics -C link-args=-sSIDE_MODULE=2 \
-C llvm-args=-enable-emscripten-cxx-exceptions=0 -Z default-visibility=hidden \
-Z link-native-libraries=no --remap-path-prefix=$HOME=/build" \
	rustup run "$NIGHTLY" cargo build -p opsz-bridge --profile web \
	--target wasm32-unknown-emscripten -Zbuild-std=std,panic_abort --target-dir dist/opsz-web

cargo build -p opsz-bridge
GODOT="$GODOT" sh "$here/import.sh" >/dev/null 2>&1
GODOT="$GODOT" sh "$here/import.sh"
out="$here/game/export/web"
rm -rf "$out"
mkdir -p "$out"
"$GODOT" --headless --path "$here/game" --export-release Web "$out/index.html" >"$out.log" 2>&1 || { cat "$out.log"; exit 1; }
if grep -E 'ERROR:|panicked' "$out.log"; then
	echo "the export has errors" >&2
	exit 1
fi
for made in index.html index.js index.wasm index.pck index.side.wasm opsz.wasm; do
	[ -s "$out/$made" ] || { echo "the export has no $made" >&2; ls -l "$out" >&2; exit 1; }
done
if cat "$out"/* | LC_ALL=C grep -qaF "$HOME/"; then
	echo "the export names this machine's folders" >&2
	exit 1
fi
du -sh "$out"
