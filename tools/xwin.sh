# Sourced by every Windows cross-build: `. tools/xwin.sh`. The only place these versions are set.
# Set one in the environment to try another.
export CARGO_XWIN_VERSION="${CARGO_XWIN_VERSION:-0.22.0}"
# xwin 0.9 finds no x86_64 headers in the 10.0.26100 SDK's packages.
export XWIN_SDK_VERSION="${XWIN_SDK_VERSION:-10.0.22621}"
export XWIN_ARCH="${XWIN_ARCH:-x86_64}"
