#!/bin/sh
# usage: pull.sh GAME. Fetches one game's LFS files, the way CI does before an image build.
# FORGEJO_USER and FORGEJO_TOKEN are the login; a run for a fork has neither.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
url=$(bash "$here/remotes.sh" url "$1")
path=$(bash "$here/remotes.sh" path "$1")
if [ -z "${FORGEJO_USER:-}" ] || [ -z "${FORGEJO_TOKEN:-}" ]; then
    echo "::error::FORGEJO_USER and FORGEJO_TOKEN are not set, so the LFS files of $1 cannot be fetched. A pull request from a fork never has them."
    exit 1
fi
# The helper reads the login from the environment, so it is in no argument list and no file.
export GIT_TERMINAL_PROMPT=0
git -c "lfs.url=$url" -c lfs.fetchexclude= -c credential.helper= \
    -c 'credential.helper=!f() { [ "$1" = get ] || exit 0; echo "username=$FORGEJO_USER"; echo "password=$FORGEJO_TOKEN"; }; f' \
    lfs pull --include="$path/**"
if grep -rlq '^version https://git-lfs' "$path"; then
    echo "::error::some files under $path are still LFS pointers"
    exit 1
fi
