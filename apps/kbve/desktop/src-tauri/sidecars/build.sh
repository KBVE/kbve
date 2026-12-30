#!/usr/bin/env bash
# Builds the Onichan sidecar binaries and stages them at the externalBin
# locations Tauri expects: sidecars/<name>-<target-triple>.
#
# Heavy native deps (llama-cpp-2, piper-rs/ort) live in these
# standalone crates (excluded from the root cargo workspace) so a normal
# `cargo build` of the app never compiles them. Run this once (or in CI)
# before `cargo tauri dev` / `build`. A sidecar newer than its sources is
# skipped; names as arguments build only those (`build.sh discord-sidecar`).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

TRIPLE="$(rustc -vV | sed -n 's/^host: //p')"
echo "target triple: $TRIPLE"

OS="$(uname -s)"
LLM_FEATURES=""
case "$OS" in
  Darwin) LLM_FEATURES="--features metal" ;;
  Linux)  LLM_FEATURES="" ;;  # add --features cuda|vulkan in CI as needed
esac

ONLY=("$@")

build_one() {
  local name="$1"; shift
  if [ ${#ONLY[@]} -gt 0 ] && [[ ! " ${ONLY[*]} " == *" $name "* ]]; then
    return
  fi
  if [ -f "./$name-$TRIPLE" ] && [ -z "$(find "$name/src" "$name/Cargo.toml" "$name/Cargo.lock" -newer "./$name-$TRIPLE" 2>/dev/null | head -1)" ]; then
    echo "==> $name is current"
    return
  fi
  echo "==> building $name $*"
  CARGO_TARGET_DIR="$SCRIPT_DIR/$name/target" \
    cargo build --release --manifest-path "$name/Cargo.toml" "$@"
  # A fresh file, not one copied over: macOS kills a signed binary rewritten in place.
  rm -f "./$name-$TRIPLE"
  cp "$name/target/release/$name" "./$name-$TRIPLE"
  echo "    staged ./$name-$TRIPLE"
}

build_one llm-sidecar $LLM_FEATURES
build_one mistralrs-sidecar $LLM_FEATURES
build_one tts-sidecar
build_one kokoro-sidecar
build_one discord-sidecar

# rMLX: built-in MLX engine (Apple Silicon only). Links mlx-c dynamically —
# `brew install mlx-c` is a build AND runtime prerequisite; for app bundles the
# two dylibs (libmlxc, libmlx) must ship alongside with fixed rpaths.
if [ ${#ONLY[@]} -eq 0 ] && [ "$OS" = "Darwin" ] && [ ! -f "./rmlx-$TRIPLE" ]; then
  if [ -d "$(brew --prefix mlx-c 2>/dev/null)" ]; then
    echo "==> building rmlx (MLX engine)"
    MLX_C_PREFIX="$(brew --prefix mlx-c)" cargo install --git https://github.com/Pushkinist/rMLX       --bin rmlx rmlx-cli --root "$SCRIPT_DIR/.rmlx-install"
    rm -f "./rmlx-$TRIPLE"
    cp "$SCRIPT_DIR/.rmlx-install/bin/rmlx" "./rmlx-$TRIPLE"
    echo "    staged ./rmlx-$TRIPLE"
  else
    echo "WARNING: mlx-c not installed (brew install mlx-c) — skipping rmlx; MLX engine unavailable"
  fi
fi

# ZONOS3 Mini: the zonos3-server of a ZONOS3 checkout (ZONOS3_DIR, default ~/zonos3-mini),
# built static so the one binary carries ggml and its Metal library. Apple Silicon only.
ZONOS3_DIR="${ZONOS3_DIR:-$HOME/zonos3-mini}"
if [ ${#ONLY[@]} -eq 0 ] && [ "$OS" = "Darwin" ] && [ ! -f "./zonos3-server-$TRIPLE" ]; then
  if [ -d "$ZONOS3_DIR/servers/ggml/ggml" ]; then
    echo "==> building zonos3-server (ZONOS3 engine)"
    cmake -S "$ZONOS3_DIR/servers/ggml" -B "$ZONOS3_DIR/servers/ggml/build-static" \
      -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF
    cmake --build "$ZONOS3_DIR/servers/ggml/build-static" -j --target zonos3-server
    cp "$ZONOS3_DIR/servers/ggml/build-static/zonos3-server" "./zonos3-server-$TRIPLE"
    echo "    staged ./zonos3-server-$TRIPLE"
  else
    echo "WARNING: no ZONOS3 checkout at $ZONOS3_DIR - skipping zonos3-server; ZONOS3 engine unavailable"
  fi
fi

# piper-rs needs espeak-ng's compiled phoneme data at runtime; the crates.io
# package ships none (and the data can't be compiled on case-insensitive APFS).
# Stage it from a system espeak-ng install.
if [ ! -d "$SCRIPT_DIR/espeak-ng-data" ]; then
  for src in /opt/homebrew/share/espeak-ng-data /usr/share/espeak-ng-data /usr/lib/*/espeak-ng-data; do
    if [ -d "$src" ]; then
      cp -RL "$src" "$SCRIPT_DIR/espeak-ng-data"
      echo "staged espeak-ng-data from $src"
      break
    fi
  done
  [ -d "$SCRIPT_DIR/espeak-ng-data" ] || echo "WARNING: espeak-ng-data not found — install espeak-ng (brew install espeak-ng); TTS will crash without it"
fi

echo "sidecars ready."
