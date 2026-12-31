#!/usr/bin/env bash
# Builds the desktop client for one Steam depot into dist/steam/<platform>/.
#
# Usage: bash apps/rareicon/game/steam/dist.sh linux|windows|macos
#
# What lands there is the whole depot: the binary and the steam_api library
# it links. The art and the locales are compiled in (`pack`, build.rs), and
# nothing else is read from disk unless a RAREICON_* dev variable asks for it.
#
# Env:
#   FEATURES                 cargo features. Defaults to `pack,steam`.
#   LINUX_GLIBC              linux: the newest glibc the binary may ask for,
#                            through cargo-zigbuild. Defaults to 2.31, Steam
#                            Linux Runtime 3.0 (sniper). `host` builds against
#                            whatever the machine has.
#   APPLE_SIGNING_IDENTITY   macos: a "Developer ID Application: ..." identity
#                            in the keychain. Unset signs ad hoc.
#   APPLE_NOTARY_PROFILE     macos: a `xcrun notarytool store-credentials`
#                            profile. Unset skips notarization.
set -euo pipefail

root=$(CDPATH='' cd -- "$(dirname -- "$0")/../../../.." && pwd)
here="$root/apps/rareicon/game/steam"
features=${FEATURES:-pack,steam}
target_dir=${CARGO_TARGET_DIR:-"$root/dist/target"}

platform=${1:-}
case "$platform" in
    linux)
        triple=x86_64-unknown-linux-gnu
        exe=rareicon
        redist=linux64/libsteam_api.so
        ;;
    windows)
        triple=x86_64-pc-windows-msvc
        exe=rareicon.exe
        redist=win64/steam_api64.dll
        ;;
    macos)
        triple=aarch64-apple-darwin
        exe=rareicon
        redist=osx/libsteam_api.dylib
        ;;
    *)
        echo "dist.sh: usage: dist.sh linux|windows|macos" >&2
        exit 2
        ;;
esac

if [ ! -f "$root/apps/rareicon/game/assets.pak" ]; then
    echo "dist.sh: apps/rareicon/game/assets.pak is missing." >&2
    echo "  Where the art is:  moon run rareicon:game-assets" >&2
    echo "  In CI it is fetched at the version apps/rareicon/game/assets.toml pins." >&2
    exit 1
fi

version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$root/apps/rareicon/game/version.toml")
out="$root/dist/steam/$platform"

# Target-scoped rather than RUSTFLAGS, so build scripts and proc macros keep
# the host's flags and their cache.
triple_env=CARGO_TARGET_$(echo "$triple" | tr 'a-z-' 'A-Z_')_RUSTFLAGS
case "$platform" in
    linux)
        # Steam does not put the depot on the loader's path.
        export "$triple_env=${!triple_env:-} -C link-arg=-Wl,-rpath,\$ORIGIN"
        ;;
    windows)
        # No console window behind the game, and no VC++ runtime to install.
        export "$triple_env=${!triple_env:-} -C target-feature=+crt-static -C link-arg=/SUBSYSTEM:WINDOWS -C link-arg=/ENTRY:mainCRTStartup"
        ;;
esac

echo "==> rareicon $version for $triple (features: $features)"
cd "$root"
cross=
if [ "$platform" = windows ]; then
    case "$(uname -s)" in
        MINGW* | MSYS* | CYGWIN*) ;;
        *) cross=xwin ;;
    esac
fi
glibc=${LINUX_GLIBC:-2.31}
if [ "$platform" = linux ] && [ "$glibc" != host ]; then
    if ! cargo zigbuild --help >/dev/null 2>&1; then
        echo "dist.sh: pinning glibc $glibc needs cargo-zigbuild and zig." >&2
        echo "  cargo install cargo-zigbuild --locked; pip install ziglang" >&2
        echo "  or LINUX_GLIBC=host to build against this machine's glibc" >&2
        exit 1
    fi
    cargo zigbuild --release -p rareicon --target "$triple.$glibc" --features "$features"
elif [ -n "$cross" ]; then
    . "$root/tools/xwin.sh"
    if ! cargo xwin --version >/dev/null 2>&1; then
        echo "dist.sh: cross-building for windows needs cargo-xwin." >&2
        echo "  cargo install cargo-xwin --version $CARGO_XWIN_VERSION --locked" >&2
        exit 1
    fi
    cargo xwin build --release -p rareicon --target "$triple" --features "$features"
else
    cargo build --release -p rareicon --target "$triple" --features "$features"
fi

built="$target_dir/$triple/release/$exe"
[ -f "$built" ] || { echo "dist.sh: cargo finished but $built is not there" >&2; exit 1; }

# The copy steamworks-sys linked against when `steam` is on; its crate source
# otherwise, so a build without the feature still packages like a shipped one.
lib=$(basename "$redist")
from=$(ls -t "$target_dir/$triple/release/build"/steamworks-sys-*/out/"$lib" 2>/dev/null | head -n 1 || true)
if [ -z "$from" ]; then
    crate=$(cargo metadata --format-version 1 |
        grep -o '"manifest_path":"[^"]*/steamworks-sys-[0-9][^"]*/Cargo.toml"' |
        sed 's/^"manifest_path":"//; s#/Cargo.toml"$##' | sort -V | tail -n 1 || true)
    from="$crate/lib/steam/redistributable_bin/$redist"
fi
[ -f "$from" ] || { echo "dist.sh: no $lib found (looked for $from)" >&2; exit 1; }

rm -rf "$out"
mkdir -p "$out"

if [ "$platform" != macos ]; then
    cp "$built" "$out/$exe"
    cp "$from" "$out/$lib"
    if [ "$platform" = linux ] && command -v objdump >/dev/null 2>&1; then
        glibc=$(objdump -T "$out/$exe" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n 1)
        echo "==> needs $glibc or newer"
    fi
    echo "==> $out"
    ls -lh "$out"
    exit 0
fi

app="$out/rareicon.app"
mkdir -p "$app/Contents/MacOS"
cp "$built" "$app/Contents/MacOS/rareicon"
# The dylib names itself @loader_path, so it sits beside the executable.
cp "$from" "$app/Contents/MacOS/$lib"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"

if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
    # Enough for Steam: it does not quarantine what it installs, so Gatekeeper
    # never asks for notarization, and Apple Silicon only needs a signature.
    echo "==> APPLE_SIGNING_IDENTITY is unset: rareicon.app is signed ad hoc, which Steam needs no more than"
    codesign --force --sign - "$app/Contents/MacOS/$lib"
    codesign --force --sign - "$app"
    codesign --verify --strict --verbose=2 "$app"
else
    echo "==> signing as $APPLE_SIGNING_IDENTITY"
    # Inside out: a bundle signature covers the nested code as already signed.
    codesign --force --timestamp --options runtime \
        --sign "$APPLE_SIGNING_IDENTITY" "$app/Contents/MacOS/$lib"
    codesign --force --timestamp --options runtime \
        --entitlements "$here/entitlements.plist" \
        --sign "$APPLE_SIGNING_IDENTITY" "$app"
    codesign --verify --strict --verbose=2 "$app"

    if [ -z "${APPLE_NOTARY_PROFILE:-}" ]; then
        echo "==> APPLE_NOTARY_PROFILE is unset: signed, not notarized"
    else
        echo "==> notarizing with profile $APPLE_NOTARY_PROFILE"
        zip="$root/dist/steam/rareicon-macos.zip"
        rm -f "$zip"
        ditto -c -k --keepParent "$app" "$zip"
        xcrun notarytool submit "$zip" --keychain-profile "$APPLE_NOTARY_PROFILE" --wait
        xcrun stapler staple "$app"
        rm -f "$zip"
    fi
fi

echo "==> $app"
ls -lh "$app/Contents/MacOS"
