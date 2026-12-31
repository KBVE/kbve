#!/usr/bin/env bash
# Build Epic's OpenRigLogic (MIT) with its Python bindings into
# target/openriglogic, for expressions.py. Built from source at a pinned
# commit rather than taken from a third-party add-on.
#
#   apps/rentearth/bake/openriglogic.sh
#
# Needs cmake, swig and python3 on PATH.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
# main, not 5.8: the characters come from UE 5.9's MetaHuman Creator.
rev="${OPENRIGLOGIC_REV:-994deb4aca3bd455729b4719b3e2ec91d0b83401}"
dir="$root/target/openriglogic"
src="$dir/src"
build="$dir/build"
for tool in cmake swig python3; do
    command -v "$tool" > /dev/null || { echo "openriglogic: need $tool" >&2; exit 2; }
done

mkdir -p "$dir"
if [[ ! -d "$src/.git" ]]; then
    git clone --filter=blob:none https://github.com/EpicGames/OpenRigLogic.git "$src"
fi
git -C "$src" fetch --quiet origin "$rev"
git -C "$src" -c advice.detachedHead=false checkout --quiet "$rev"

# SWIG 4.5 no longer defines this, and RigLogic.i still uses it to find the
# DNA module's type table.
shim="$dir/swig_shim.h"
printf '#ifndef SWIG_EXPAND_AND_QUOTE_STRING\n#define SWIG_EXPAND_AND_QUOTE_STRING(x) SWIG_QUOTE_STRING(x)\n#endif\n' > "$shim"

cmake -S "$src" -B "$build" -DCMAKE_BUILD_TYPE=Release -DRL_BUILD_PYTHON_WRAPPER=3 \
    -DREAD_ONLY_SOURCE_TREE=ON -DPython3_EXECUTABLE="$(command -v python3)" \
    "-DCMAKE_CXX_FLAGS=-include $shim" > "$dir/configure.log"
cmake --build "$build" -j 8 --target py3dna py3riglogic > "$dir/build.log"

# Python imports extension modules as .so; CMake names them .dylib on macOS.
for mod in dna riglogic; do
    for lib in "$build/python/$mod"/_py3*.dylib; do
        [[ -e "$lib" ]] && ln -sf "$(basename "$lib")" "${lib%.dylib}.so"
    done
done
OPENRIGLOGIC="$build" python3 -I -c 'import os, sys; b = os.environ["OPENRIGLOGIC"]; sys.path[:0] = [b + "/python/dna", b + "/python/riglogic"]; import dna, riglogic; print("openriglogic: ok", b)'
