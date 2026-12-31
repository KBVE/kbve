#!/bin/sh
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tree/tools/version-sync" "$tmp/tree/docs/project" "$tmp/bin"
cp "$here/sync.sh" "$here/deploy-push.sh" "$tmp/tree/tools/version-sync/"
cat >"$tmp/tree/docs/project/app.mdx" <<'EOF'
---
app_name: app
version: "1.0"
image: example/app
version_toml: version.toml
---
EOF
printf 'version = "1.0"\n' >"$tmp/tree/version.toml"
cat >"$tmp/bin/git" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >>"$GIT_LOG"
case "$1" in
    rev-parse) echo false ;;
    show) cat "$DOC_FIXTURE" ;;
    diff) exit 1 ;;
esac
EOF
chmod +x "$tmp/bin/git"
export PATH="$tmp/bin:$PATH" GIT_LOG="$tmp/git.log" DOC_FIXTURE="$tmp/tree/docs/project/app.mdx"
export GH_TOKEN=example GITHUB_REPOSITORY=example/repo
cd "$tmp/tree"

for branch in dev main; do
    : >"$GIT_LOG"
    if [ "$branch" = dev ]; then unset DEPLOY_BRANCH; else DEPLOY_BRANCH=main; export DEPLOY_BRANCH; fi
    [ "$(sh tools/version-sync/sync.sh upstream app)" = "1.0" ]
    grep -Fx "fetch -q origin $branch" "$GIT_LOG" >/dev/null
    : >"$GIT_LOG"
    cp tools/version-sync/sync.sh "$tmp/sync.sh"
    printf '#!/bin/sh\n[ "$1" != version ] || echo 1.0\n' >tools/version-sync/sync.sh
    sh tools/version-sync/deploy-push.sh app >/dev/null
    mv "$tmp/sync.sh" tools/version-sync/sync.sh
    grep -Fx "push -q https://x-access-token:example@github.com/example/repo.git HEAD:$branch" "$GIT_LOG" >/dev/null
done
echo 'test-deploy-branch: default dev and explicit main passed.'
