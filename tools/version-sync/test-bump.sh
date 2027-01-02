#!/bin/sh
# Bumps apps in a scratch tree: a bump writes the page, version.toml and the
# manifests, or, when one of them is wrong, nothing at all.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tools/version-sync" "$tmp/docs/project" "$tmp/kube" "$tmp/part"
cp "$here/sync.sh" "$tmp/tools/version-sync/"
cd "$tmp"
cat >docs/project/app.mdx <<'X'
---
app_name: app
version: "1.0.0"
image: ghcr.io/kbve/kbve/app
version_toml: version.toml
version_target: Cargo.toml
deployment_yaml: kube/app.yaml
parts:
    - key: part
      app_name: part
      version: "2.0.0"
      image: ghcr.io/kbve/kbve/part
      version_toml: part/version.toml
      deployment_yaml: kube/gone.yaml
---
X
echo 'version = "1.0.0"' >version.toml
echo 'version = "2.0.0"' >part/version.toml
printf '[package]\nname = "app"\nversion = "0.1.0"\n' >Cargo.toml
printf '      image: registry.example.com/kbve/old/app:0.9.0\n      image: other/app:3\n' >kube/app.yaml

sync() { sh tools/version-sync/sync.sh "$@"; }

[ "$(sync apps version.toml)" = app ]
[ "$(sync apps part/version.toml)" = part ]

sync bump app 1.1.0 >/dev/null
[ "$(sync version app)" = 1.1.0 ]
[ "$(sync version part)" = 2.0.0 ]
grep -Fxq 'version = "1.1.0"' version.toml
grep -Fxq '      image: ghcr.io/kbve/kbve/app:1.1.0' kube/app.yaml
grep -Fxq '      image: other/app:3' kube/app.yaml
grep -Fxq 'version = "0.1.0"' Cargo.toml

sync stamp app >/dev/null
grep -Fxq 'version = "1.1.0"' Cargo.toml

if sync bump part 2.1.0 2>/dev/null; then
    echo 'test-bump: a missing manifest was accepted' >&2
    exit 1
fi
[ "$(sync version part)" = 2.0.0 ]
grep -Fxq 'version = "2.0.0"' part/version.toml

echo 'version = "1.1.0.001-2"' >version.toml
sync stamp app >/dev/null
grep -Fxq 'version = "1.1.0.001-2"' version.toml

# A main-published image cannot be named by the live manifest until main has
# merged and the protected runner has published its new tag.
printf 'version = "1.1.0"\npublish_on = "main"\n' >version.toml
sync bump app 1.2.0 >/dev/null
grep -Fxq 'version = "1.2.0"' version.toml
[ "$(sync version app)" = 1.2.0 ]
grep -Fxq '      image: ghcr.io/kbve/kbve/app:1.1.0' kube/app.yaml
sync deploy app >/dev/null
grep -Fxq '      image: ghcr.io/kbve/kbve/app:1.2.0' kube/app.yaml

cat >docs/project/game.mdx <<'X'
---
app_name: game
version: "0.1.0"
version_toml: part/game.toml
---
X
printf 'version = "0.1.0"\npublish = false\n' >part/game.toml
sync bump game 0.1.1 >/dev/null
[ "$(sync version game)" = 0.1.1 ]
grep -Fxq 'version = "0.1.1"' part/game.toml
grep -Fxq 'publish = false' part/game.toml
echo 'deployment_yaml: kube/app.yaml' >extra
sed '/^version_toml/r extra' docs/project/game.mdx >game.tmp && mv game.tmp docs/project/game.mdx
if sync bump game 0.1.2 2>/dev/null; then
    echo 'test-bump: a page with a manifest and no image was accepted' >&2
    exit 1
fi
[ "$(sync version game)" = 0.1.1 ]
echo 'test-bump: passed'
