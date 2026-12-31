#!/bin/sh
# Rust library, Kotlin service, then the APK. `build-android.sh [debug|release]`
set -eu
here=$(cd "$(dirname "$0")" && pwd)
kind=${1:-debug}
GODOT=$(sh "$here/../../godot/find.sh")
: "${ANDROID_HOME:=$HOME/Library/Android/sdk}"
ndk=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)
clang=$(ls "$ndk"/toolchains/llvm/prebuilt/*/bin/aarch64-linux-android29-clang)
export ANDROID_HOME

# Phones with 16 KB pages refuse a library aligned to 4 KB.
(cd "$here/gdext" &&
    CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$clang" \
    CC_aarch64_linux_android="$clang" \
    AR_aarch64_linux_android="$(dirname "$clang")/llvm-ar" \
    CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
    cargo build --release --target aarch64-linux-android)
target=$(cd "$here/../.." && echo "${CARGO_TARGET_DIR:-$PWD/target}")
mkdir -p "$here/app/bin/android/arm64-v8a" "$here/app/addons/geoatlas_droid/bin" "$here/app/export"
cp "$target/aarch64-linux-android/release/libgeoatlas.so" "$here/app/bin/android/arm64-v8a/"

(cd "$here/droid" && ./gradlew -q --console=plain assembleRelease)
cp "$here/droid/build/outputs/aar/geoatlas-droid-release.aar" "$here/app/addons/geoatlas_droid/bin/"

cd "$here/app"
if [ ! -f android/build/config.gradle ]; then
    mkdir -p android/build
    templates="$HOME/Library/Application Support/Godot/export_templates/4.8.stable"
    [ -d "$templates" ] || templates="${XDG_DATA_HOME:-$HOME/.local/share}/godot/export_templates/4.8.stable"
    unzip -q "$templates/android_source.zip" -d android/build
    touch android/build/.gdignore
    printf '4.8.stable' >android/.build_version
fi
# Gradle uses the NDK only to strip symbols, so the installed one will do.
sed -i.bak "s/ndkVersion  *: '[^']*'/ndkVersion: '$(basename "$ndk")'/" android/build/config.gradle
sh "$here/import.sh"
"$GODOT" --headless --path . "--export-$kind" Android "export/geoatlas-$kind.apk"
[ -s "export/geoatlas-$kind.apk" ]
