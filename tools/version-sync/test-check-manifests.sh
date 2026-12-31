#!/bin/sh
# Checks a local kube checkout, then synthetic trees, never an opted-in tree.
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$here/../.." && pwd)
tmp="$root/.version-sync-manifests-test-$$"
mkdir "$tmp"
trap 'rm -rf "$tmp"' EXIT
unset VERSION_SYNC_MANIFEST_ROOT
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

# The project docs are comparable only where the checkout has its own kube/.
# The external opt-in is unset above so tests never read an external tree.
if [ -d "$root/kube" ]; then
    expect 'the tree as it stands agrees' 0 '' "$here/check-manifests.sh"
else
    echo 'skip  the tree as it stands (no kube/ here, so the docs name manifests that are not)'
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

# Execute the actual Moon shell guard without requiring Moon in bare Alpine.
moon_script="$tmp/moon-check.sh"
awk '
    /^    check-manifests:/ { task = 1; next }
    task && /^        script:/ { script = 1; next }
    script && /^        inputs:/ { exit }
    script { sub(/^            /, ""); print }
' "$here/moon.yml" >"$moon_script"
[ -s "$moon_script" ]
cd "$tmp"
expect 'Moon skips only without local kube and opt-in' 0 'no kube/' "$moon_script"

doc kube/demo/version.toml kube/demo/target.yaml apps/demo/version.toml
expect 'direct default check does not skip missing kube references' 1 '^FAIL   demo .*kube/demo/version.toml' "$script"

external="$tmp/external source"
mkdir -p "$external/kube/demo" "$external/apps/demo" "$external/docs/project"
echo 'version = "1.2.0"' >"$external/kube/demo/version.toml"
: >"$external/kube/demo/target.yaml"
echo 'version = "9.9.9"' >"$external/apps/demo/version.toml"
echo 'not checkout frontmatter' >"$external/docs/project/demo.mdx"
export VERSION_SYNC_MANIFEST_ROOT="$external"
expect 'overlay uses kube versions and targets but checkout docs and non-kube versions' 0 'no project doc declares' "$script"
expect 'Moon runs an opted-in check without local kube' 0 'no project doc declares' "$moon_script"

manifest_doc() {
    doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml
    sed -i '/^title:/a\
service_yaml: "kube/demo/service file.yaml"\
deployment_yaml: "kube/demo/deployment file.yaml"\
ssh_host_key: "synthetic-fingerprint"\
ports:\
    - name: web\
      port: 8080\
      target_port: 8081\
      protocol: TCP' "$tmp/docs/project/demo.mdx"
}
cat >"$external/kube/demo/service file.yaml" <<'EOF'
kind: Service
spec:
    ports:
        - name: web
          port: 8080
          targetPort: 8081
          protocol: TCP
EOF
cat >"$external/kube/demo/deployment file.yaml" <<'EOF'
kind: Deployment
spec:
    containers:
        - ports:
              - containerPort: 8081
          env:
              - name: SSH_HOST_KEY_FINGERPRINT
                value: "synthetic-fingerprint"
EOF
manifest_doc
expect 'overlay checks service, container ports and SSH fingerprint with spaced paths' 0 'ssh host key matches' "$script"

# A conflicting checkout kube cannot override an explicit source selection.
mkdir -p "$tmp/kube/demo"
cp "$external/kube/demo/"* "$tmp/kube/demo/"
sed -i 's/8081/9999/' "$tmp/kube/demo/service file.yaml"
expect 'external manifests win over conflicting local kube' 0 'ports match' "$script"
sed -i 's/8081/9999/' "$external/kube/demo/service file.yaml"
expect 'external service drift fails' 1 '^DRIFT  demo .*ports differ' "$script"
sed -i 's/9999/8081/' "$external/kube/demo/service file.yaml"
sed -i 's/8081/9999/' "$external/kube/demo/deployment file.yaml"
expect 'external container port drift fails' 1 '^DRIFT  demo .*opens no containerPort' "$script"
sed -i 's/9999/8081/; s/synthetic-fingerprint/different-fingerprint/' "$external/kube/demo/deployment file.yaml"
expect 'external SSH fingerprint drift fails' 1 '^DRIFT  demo .*SSH_HOST_KEY_FINGERPRINT' "$script"
cp "$tmp/kube/demo/deployment file.yaml" "$external/kube/demo/deployment file.yaml"

doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml
sed -i '/^title:/a\
service_yaml: "kube/demo/missing-service.yaml"\
deployment_yaml: "kube/demo/missing.yaml"' "$tmp/docs/project/demo.mdx"
unset VERSION_SYNC_MANIFEST_ROOT
expect 'default ignores unused missing service and deployment references' 0 'no project doc declares' "$script"
export VERSION_SYNC_MANIFEST_ROOT="$external"
expect 'missing declared deployment fails even without ports or SSH metadata' 1 '^FAIL   demo .*deployment_yaml .*missing' "$script"
expect 'opt-in fails unused missing service reference' 1 '^FAIL   demo .*service_yaml .*missing' "$script"
manifest_doc
sed -i '/^ssh_host_key:/d; s|kube/demo/deployment file.yaml|kube/demo/missing.yaml|' "$tmp/docs/project/demo.mdx"
sed -i 's/9999/8081/' "$tmp/kube/demo/service file.yaml"
unset VERSION_SYNC_MANIFEST_ROOT
expect 'default keeps ports-only missing deployment behavior' 0 'ports match' "$script"
export VERSION_SYNC_MANIFEST_ROOT="$external"
expect 'opt-in fails ports-only missing deployment' 1 '^FAIL   demo .*deployment_yaml .*missing' "$script"
manifest_doc
sed -i 's|kube/demo/deployment file.yaml|kube/demo/missing.yaml|' "$tmp/docs/project/demo.mdx"
unset VERSION_SYNC_MANIFEST_ROOT
missing_status=0
awk '{ print }' "$tmp/kube/demo/missing.yaml" >/dev/null 2>&1 || missing_status=$?
expect 'default missing SSH deployment still fails rather than silently continuing' "$missing_status" 'missing.yaml' "$script"
export VERSION_SYNC_MANIFEST_ROOT="$external"
expect 'opt-in missing SSH deployment fails clearly' 1 '^FAIL   demo .*deployment_yaml .*missing' "$script"
manifest_doc

rm "$external/kube/demo/service file.yaml"
expect 'missing external service does not fall back' 1 '^FAIL   demo .*service_yaml .*missing' "$script"
cp "$tmp/kube/demo/service file.yaml" "$external/kube/demo/service file.yaml"
rm "$external/kube/demo/deployment file.yaml"
expect 'missing external deployment does not fall back' 1 '^FAIL   demo .*deployment_yaml .*missing' "$script"
cp "$tmp/kube/demo/deployment file.yaml" "$external/kube/demo/deployment file.yaml"

doc kube/demo/version.toml kube/demo/target.yaml apps/demo/version.toml
rm "$external/kube/demo/version.toml"
expect 'missing external version does not fall back' 1 '^FAIL   demo .*kube/demo/version.toml' "$script"
echo 'version = "9.9.9"' >"$external/kube/demo/version.toml"
expect 'external version drift is checked' 1 '^DRIFT  demo .*kube/demo/version.toml says 9.9.9' "$script"
echo 'version = "1.2.0"' >"$external/kube/demo/version.toml"
rm "$external/kube/demo/target.yaml"
expect 'missing external target does not fall back' 1 '^FAIL   demo .*kube/demo/target.yaml' "$script"
: >"$external/kube/demo/target.yaml"

# Existing outside files must not make traversal references valid.
echo 'version = "1.2.0"' >"$external/outside.toml"
: >"$external/outside.yaml"
doc kube/../outside.toml kube/demo/target.yaml apps/demo/version.toml
expect 'opt-in rejects version traversal before reading an existing outside file' 1 'opted-in kube reference contains traversal' "$script"
echo 'version = "1.2.0"' >"$tmp/outside.toml"
unset VERSION_SYNC_MANIFEST_ROOT
expect 'default retains existing relative kube reference resolution' 0 'no project doc declares' "$script"
export VERSION_SYNC_MANIFEST_ROOT="$external"
doc kube/demo/version.toml kube/../outside.yaml apps/demo/version.toml
expect 'opt-in rejects target traversal' 1 'opted-in kube reference contains traversal' "$script"
doc apps/demo/version.toml apps/demo/Cargo.toml kube/demo/../../outside.toml
expect 'opt-in rejects nested part version traversal' 1 'opted-in kube reference contains traversal' "$script"
manifest_doc
sed -i 's|kube/demo/service file.yaml|kube/../outside.yaml|' "$tmp/docs/project/demo.mdx"
expect 'opt-in rejects service traversal' 1 'opted-in kube reference contains traversal' "$script"
manifest_doc
sed -i 's|kube/demo/deployment file.yaml|kube/demo/..|' "$tmp/docs/project/demo.mdx"
expect 'opt-in rejects terminal deployment traversal component' 1 'opted-in kube reference contains traversal' "$script"
doc 'kube/..\outside.toml' kube/demo/target.yaml apps/demo/version.toml
expect 'opt-in rejects backslash-separated traversal' 1 'opted-in kube reference contains traversal' "$script"
echo 'version = "1.2.0"' >"$external/kube/demo/..version.toml"
doc kube/demo/..version.toml kube/demo/target.yaml apps/demo/version.toml
expect 'opt-in permits filenames beginning with two dots' 0 'no project doc declares' "$script"

doc apps/demo/version.toml apps/demo/Cargo.toml apps/demo/version.toml
cp "$tmp/apps/demo/Cargo.toml" "$external/apps/demo/Cargo.toml"
rm "$tmp/apps/demo/Cargo.toml"
expect 'non-kube target must exist in checkout not external root' 1 '^FAIL   demo .*apps/demo/Cargo.toml' "$script"
: >"$tmp/apps/demo/Cargo.toml"
rm "$tmp/apps/demo/version.toml"
expect 'non-kube version must exist in checkout not external root' 1 '^FAIL   demo .*apps/demo/version.toml' "$script"
echo 'version = "1.2.0"' >"$tmp/apps/demo/version.toml"
manifest_doc
cp "$external/kube/demo/service file.yaml" "$tmp/apps/demo/service.yaml"
sed -i 's/9999/8081/' "$tmp/apps/demo/service.yaml"
cp "$external/kube/demo/deployment file.yaml" "$tmp/apps/demo/deployment.yaml"
sed -i 's|kube/demo/service file.yaml|apps/demo/service.yaml|; s|kube/demo/deployment file.yaml|apps/demo/deployment.yaml|' "$tmp/docs/project/demo.mdx"
expect 'non-kube manifest references use checkout' 0 'ssh host key matches' "$script"
echo 'version = "1.2.0"' >"$tmp/apps/demo/version file.toml"
doc '"apps/demo/version file.toml"' apps/demo/Cargo.toml '"apps/demo/version file.toml"'
expect 'quoted non-kube version paths with spaces work' 0 'no project doc declares' "$script"

mkdir "$tmp/caller"
cd "$tmp/caller"
VERSION_SYNC_MANIFEST_ROOT='../external source'
CDPATH="$tmp"
export CDPATH
expect 'relative root resolves before checkout cd and ignores CDPATH output' 0 'no project doc declares' "$script"
unset CDPATH
cd "$tmp"

VERSION_SYNC_MANIFEST_ROOT=''
expect 'empty opt-in fails even with local kube' 1 'VERSION_SYNC_MANIFEST_ROOT is empty' "$script"
expect 'Moon does not skip empty opt-in' 1 'VERSION_SYNC_MANIFEST_ROOT is empty' "$moon_script"
VERSION_SYNC_MANIFEST_ROOT="$tmp/nonexistent"
expect 'nonexistent root fails without exposing its path' 1 'must be an existing directory' "$script"
expect 'Moon fails nonexistent root' 1 'must be an existing directory' "$moon_script"
VERSION_SYNC_MANIFEST_ROOT="$tmp/apps/demo/Cargo.toml"
expect 'file root fails' 1 'must be an existing directory' "$script"
expect 'Moon fails file root' 1 'must be an existing directory' "$moon_script"
VERSION_SYNC_MANIFEST_ROOT="$tmp/caller"
expect 'root without kube fails' 1 'must contain a kube/' "$script"
expect 'Moon fails root without kube' 1 'must contain a kube/' "$moon_script"
mkdir "$tmp/caller/kube"
rmdir "$tmp/caller/kube"
: >"$tmp/caller/kube"
expect 'kube must be a directory' 1 'must contain a kube/' "$script"
rm "$tmp/caller/kube"

unset VERSION_SYNC_MANIFEST_ROOT
manifest_doc
sed -i 's/9999/8081/' "$tmp/kube/demo/service file.yaml"
expect 'unset opt-in retains local manifest semantics' 0 'ssh host key matches' "$script"
expect 'Moon runs when local kube exists without opt-in' 0 'ssh host key matches' "$moon_script"

exit "$failed"
