#!/bin/sh
# Runs check-manifests.sh on the tree, then on a scratch tree whose one project
# doc names version files that are there and then ones that are not.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
failed=0

# expect <name> <exit status> <pattern a line of the output must match> <script>
expect() {
    status=0
    out=$(sh "$4" 2>&1) || status=$?
    if [ "$status" -eq "$2" ] && printf '%s\n' "$out" | grep -q "$3"; then
        echo "ok    $1"
    else
        printf 'FAIL  %s: exit %s\n%s\n' "$1" "$status" "$out" >&2
        failed=1
    fi
}

# These have project docs and are still to move here (#17559). The live tree is
# comparable once they have; delete this list then.
waiting=
for dir in apps/chuckrpg/game apps/rareicon/server services/bbs; do
    [ -d "$root/$dir" ] || waiting="$waiting $dir"
done
if [ -z "$waiting" ]; then
    expect 'the tree as it stands agrees' 0 '' "$here/check-manifests.sh"
else
    echo "skip  the tree as it stands (still to move here:$waiting)"
fi

script="$tmp/tools/version-sync/check-manifests.sh"
mkdir -p "$tmp/tools/version-sync" "$tmp/docs/project" "$tmp/apps/demo"
cp "$here/check-manifests.sh" "$script"
echo 'version = "1.2.0"' >"$tmp/apps/demo/version.toml"
: >"$tmp/apps/demo/Cargo.toml"

# doc <version_toml> <version_target> <part version_toml> [version] [part version]
doc() {
    cat >"$tmp/docs/project/demo.mdx" <<EOF
---
title: Demo
version: "${4:-1.2.0}"
version_toml: $1
version_target: "$2"
parts:
    - app_name: demo-part
      version: "${5:-1.2.0}"
      version_toml: $3
---
EOF
}

doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml
expect 'version files that exist pass' 0 'no project doc declares' "$script"

doc apps/gone/version.toml apps/demo/Cargo.toml apps/demo/version.toml
expect 'a missing version_toml fails' 1 '^FAIL   demo .*apps/gone/version.toml' "$script"

doc apps/demo/version.toml apps/gone/Cargo.toml apps/demo/version.toml
expect 'a missing quoted version_target fails' 1 '^FAIL   demo .*apps/gone/Cargo.toml' "$script"

doc apps/demo/version.toml apps/demo/Cargo.toml apps/gone/part.toml
expect 'a missing version_toml in a part fails' 1 '^FAIL   demo .*apps/gone/part.toml' "$script"

doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml 9.9.9
expect 'a version_toml at another version fails' 1 '^DRIFT  demo .*says 9.9.9, apps/demo/version.toml says 1.2.0' "$script"

doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml 1.2.0 1.3.0
expect 'a part at another version fails' 1 '^DRIFT  demo .*says 1.3.0' "$script"

echo 'version = "1.2.0.001-2"' >"$tmp/apps/demo/version.toml"
doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml
expect 'a build of the doc version passes' 0 'no project doc declares' "$script"

exit "$failed"
