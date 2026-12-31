#!/bin/sh
# Builds the browser game into the website's public/play/build.
#
# wasm-bindgen must run on cargo's output or the module is unloadable. wgpu
# picks its backend at compile time, so WebGPU and WebGL2 are two modules.
# Both carry `net`, gated at runtime -- see `net::wanted`.
#
# Usage: sh apps/rareicon/game/wasm.sh [--debug]
#
# Env:
#   OUT_DIR      WebGPU output. Defaults to the website's public/play/build.
#   OUT_DIR_GL2  WebGL2 output. Defaults to "$OUT_DIR-gl2".
#   SKIP_GL2     `1` builds only the WebGPU module.
#   WASM_OPT     `0` skips the wasm-opt pass. On by default when wasm-opt is on PATH.
#   THREADS      `0` builds without shared memory, so `bevy_tasker` has no web
#                workers and everything handed to it runs on the frame. On by
#                default, because that is what ships and a module built the
#                other way is one nobody has tested. Needs nightly.
#   FEATURES     Extra cargo features for both modules, e.g. `clock` to name the
#                systems behind every frame over budget. Never for a release.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
profile=release
cargo_profile_flag=--release

for arg in "$@"; do
    case "$arg" in
        --debug)
            # Larger and slower, but keeps panic messages and stack traces.
            profile=debug
            cargo_profile_flag=
            ;;
        *)
            echo "wasm.sh: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

out=${OUT_DIR:-"$root/apps/rareicon/web/astro/public/play/build"}
# The page shows "did not start" if the WebGL2 directory is missing.
out_gl2=${OUT_DIR_GL2:-"$out-gl2"}

# Threads: off by default. Needs nightly, a rebuilt std, and a cross-origin
# isolated page. Bevy's schedule stays single-threaded on wasm32; only work
# spawned into `bevy_tasker` leaves the frame. Every flag is load-bearing:
#
#   * `+atomics` alone fails silently: wasm-bindgen writes single-threaded glue.
#     `--shared-memory` and `--import-memory` are what make it threaded.
#   * Without `--export=__heap_base`, wasm-bindgen fails to inject the thread id.
#   * Without `--export=__wasm_init_tls`, lld collects the function as unreachable.
#
# `--max-memory` is 2 GiB, not 4: some engines reserve a shared memory's
# maximum up front.
#
# RUSTFLAGS replaces the `.cargo/config.toml` target table, so the getrandom
# cfg is repeated here or linking fails. simd128 is set here rather than there
# because other crates in the workspace check against wasm32 too, and this is
# the one module whose runtime we choose: every browser with WebGPU or WebGL2
# has shipped wasm SIMD for years.
buildstd=
rustflags="-C target-feature=+simd128 --cfg getrandom_backend=\"wasm_js\""
threads_wasm_opt=
if [ "${THREADS:-1}" = "1" ]; then
    threads_wasm_opt=--enable-threads
    buildstd="-Z build-std=panic_abort,std"
    rustflags="$rustflags \
        -C target-feature=+atomics,+bulk-memory,+mutable-globals \
        -C link-arg=--shared-memory \
        -C link-arg=--import-memory \
        -C link-arg=--max-memory=2147483648 \
        -C link-arg=--export=__heap_base \
        -C link-arg=--export=__wasm_init_tls \
        -C link-arg=--export=__tls_base \
        -C link-arg=--export=__tls_size \
        -C link-arg=--export=__tls_align"

    if ! rustup toolchain list 2>/dev/null | grep -q '^nightly'; then
        echo "wasm.sh: THREADS=1 needs a nightly compiler, which is not installed." >&2
        echo "  rustup toolchain install nightly" >&2
        echo "  rustup component add rust-src --toolchain nightly" >&2
        exit 1
    fi

    # Nightly's own bin directory ahead of everything, rather than
    # `cargo +nightly`. Under moon the cargo on PATH is the pinned toolchain's
    # real binary and not a rustup shim, so it rejects a `+toolchain` directive
    # -- and `rustup run` is not enough either, because cargo then finds the
    # pinned `rustc` on PATH and `-Z build-std` goes looking for its sources.
    PATH="$(dirname "$(rustup which --toolchain "${NIGHTLY:-nightly}" cargo)"):$PATH"
    export PATH
    RUSTUP_TOOLCHAIN=${NIGHTLY:-nightly}
    export RUSTUP_TOOLCHAIN
fi

# wasm-bindgen's CLI and crate share an ABI that changes between patch
# releases; check here so the error says what to install.
want=$(sed -n "s/^wasm-bindgen = .*version = '=\\([0-9.]*\\)'.*/\\1/p" "$root/Cargo.toml")
if ! command -v wasm-bindgen >/dev/null 2>&1; then
    echo "wasm.sh: wasm-bindgen is not installed." >&2
    echo "  cargo install wasm-bindgen-cli --version $want --locked" >&2
    exit 1
fi
have=$(wasm-bindgen --version | awk '{print $2}')
if [ "$have" != "$want" ]; then
    echo "wasm.sh: wasm-bindgen $have is installed, the crate is pinned to $want." >&2
    echo "  cargo install wasm-bindgen-cli --version $want --locked --force" >&2
    exit 1
fi

# The browser build `include_bytes!`s the container (see `pack.rs`); check
# here so the error mentions the art rather than a bare path.
pak="$root/apps/rareicon/game/assets.pak"
if [ ! -f "$pak" ]; then
    echo "wasm.sh: apps/rareicon/game/assets.pak is missing." >&2
    echo "  The browser build carries the art inside the module; a native build does not." >&2
    echo "  Where the art is:  moon run rareicon:game-assets" >&2
    echo "  In CI it is fetched rather than built, because the art is gitignored." >&2
    exit 1
fi

# What the start page compares against the server's /version before it offers
# online play; netcode drops a protocol mismatch without saying so.
client_version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' \
    "$root/apps/rareicon/web/server/version.toml")
protocol=$(sed -n 's/^pub const PROTOCOL_ID: u64 = 0x\([0-9A-Fa-f_]*\);$/\1/p' \
    "$root/crates/mmorpg_net/src/dim2.rs" | tr -d _ | tr 'A-F' 'a-f')
if [ ${#protocol} -ne 16 ] || [ -z "$client_version" ]; then
    echo "wasm.sh: no PROTOCOL_ID in dim2.rs, or no version in web/server/version.toml" >&2
    exit 1
fi

# cargo writes every variant to the same path, so variants build sequentially
# and wasm-bindgen must run before the next cargo.
build_one() {
    feature=$1
    dest=$2

    echo "==> cargo ($profile, $feature)"
    cd "$root"
    # shellcheck disable=SC2086
    RUSTFLAGS="$rustflags" \
        cargo build -p rareicon --target wasm32-unknown-unknown \
        --features "$feature${FEATURES:+,$FEATURES}" $cargo_profile_flag $buildstd

    module="${CARGO_TARGET_DIR:-$root/dist/target}/wasm32-unknown-unknown/$profile/rareicon.wasm"

    echo "==> wasm-bindgen ($feature)"
    rm -rf "$dest"
    mkdir -p "$dest"
    # Both variants use `--out-name rareicon`; the page picks one by directory.
    wasm-bindgen \
        --target web \
        --no-typescript \
        --out-dir "$dest" \
        --out-name rareicon \
        "$module"

    if [ "${WASM_OPT:-1}" != "0" ] && command -v wasm-opt >/dev/null 2>&1; then
        echo "==> wasm-opt ($feature)"
        # -O3, not -Oz: the module is served brotli'd, which closes most of the
        # size gap, and frame time is what the player feels after the first
        # load. `--enable-simd` must match the simd128 rustflag or wasm-opt
        # refuses the module; `--enable-threads` likewise on a shared-memory
        # module, or the output will not instantiate.
        wasm-opt -O3 --enable-bulk-memory --enable-nontrapping-float-to-int \
            --enable-simd $threads_wasm_opt \
            -o "$dest/rareicon_bg.wasm.opt" "$dest/rareicon_bg.wasm"
        mv "$dest/rareicon_bg.wasm.opt" "$dest/rareicon_bg.wasm"
    fi

    # One worker per build directory: it must join the module the page loaded.
    if [ "${THREADS:-1}" = "1" ]; then
        cp "$root/apps/rareicon/game/worker.js" "$dest/worker.js"
    fi
    # The game's own worker, which imports the same glue; see `src/offscreen.rs`.
    cp "$root/apps/rareicon/game/game-worker.js" "$dest/game-worker.js"

    # Content-hashed names: the glue calls the module by generated symbols
    # renumbered each build, so a cached glue with a fresh module throws
    # "wasm.__wasm_bindgen_func_elem_N is not a function". This lets
    # `cache_headers` in web/server/src/http.rs mark them `immutable`.
    #
    # Hash after wasm-opt, and the glue only after rewriting it to name the
    # hashed module.
    hash_of() {
        # sha256sum on Linux, shasum on macOS.
        { sha256sum "$1" 2>/dev/null || shasum -a 256 "$1"; } | cut -c1-16
    }

    wasm_hash=$(hash_of "$dest/rareicon_bg.wasm")
    mv "$dest/rareicon_bg.wasm" "$dest/rareicon_bg.$wasm_hash.wasm"
    # Not `sed -i`: GNU and BSD disagree on its argument.
    sed "s/rareicon_bg\.wasm/rareicon_bg.$wasm_hash.wasm/g" \
        "$dest/rareicon.js" > "$dest/rareicon.js.tmp"
    mv "$dest/rareicon.js.tmp" "$dest/rareicon.js"

    glue_hash=$(hash_of "$dest/rareicon.js")
    mv "$dest/rareicon.js" "$dest/rareicon.$glue_hash.js"

    game_hash=$(hash_of "$dest/game-worker.js")
    mv "$dest/game-worker.js" "$dest/game-worker.$game_hash.js"

    worker_name=""
    if [ "${THREADS:-1}" = "1" ]; then
        worker_hash=$(hash_of "$dest/worker.js")
        mv "$dest/worker.js" "$dest/worker.$worker_hash.js"
        worker_name="worker.$worker_hash.js"
    fi

    # The one unhashed file; it must not be cached hard.
    cat > "$dest/build.json" <<JSON
{
  "glue": "rareicon.$glue_hash.js",
  "wasm": "rareicon_bg.$wasm_hash.wasm",
  "worker": "$worker_name",
  "game": "game-worker.$game_hash.js",
  "version": "$client_version",
  "protocol": "$protocol"
}
JSON

    echo "==> $dest"
    ls -lh "$dest"
}

build_one web,net "$out"
if [ "${SKIP_GL2:-0}" = "0" ]; then
    build_one web-gl2,net "$out_gl2"
else
    echo "==> skipping the WebGL2 module (SKIP_GL2)"
fi
