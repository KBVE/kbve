#!/bin/sh
# Points this clone's pre-push, shared by all its worktrees, at tools/hooks/pre-push.
# A checkout without that file falls back to the plain git-lfs hook.
# Where core.hooksPath is set, as husky sets it, git reads its hooks from there and never
# from the folder this writes to, so nothing is written: .husky/pre-push calls the guard itself.
set -eu
path=$(git config --get core.hooksPath || true)
if [ -n "$path" ]; then
	echo "core.hooksPath is $path, so git does not read the hooks folder this installs into."
	echo "husky sets it to .husky/_, and .husky/pre-push runs tools/hooks/pre-push --guard."
	echo "If you set it yourself, call that from your own pre-push. Nothing was installed."
	top=$(git rev-parse --show-toplevel 2>/dev/null || pwd)
	if [ ! -f "$top/$path/pre-push" ] && [ ! -f "$path/pre-push" ]; then
		echo "But $path/pre-push is not in this worktree, so git runs no pre-push here at all."
		echo "husky writes it on 'pnpm install' (its prepare script), once in each worktree."
	fi
	exit 0
fi
hooks=$(git rev-parse --path-format=absolute --git-common-dir)/hooks
mkdir -p "$hooks"
cat >"$hooks/pre-push" <<'EOF'
#!/bin/sh
hook="$(git rev-parse --show-toplevel)/tools/hooks/pre-push"
[ -x "$hook" ] && exec "$hook" "$@"
command -v git-lfs >/dev/null 2>&1 || { printf >&2 '\n%s\n\n' "This repository is configured for Git LFS but 'git-lfs' was not found on your path."; exit 2; }
exec git lfs pre-push "$@"
EOF
chmod +x "$hooks/pre-push"
echo "installed $hooks/pre-push"
