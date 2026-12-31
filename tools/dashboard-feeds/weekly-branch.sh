#!/usr/bin/env bash
set -euo pipefail

base=dev
prefix=trunk/dashboard-feeds-
git config user.name 'github-actions[bot]'
git config user.email '41898282+github-actions[bot]@users.noreply.github.com'

case "${1:-}" in
    prepare)
        prs=$(gh pr list --repo "$GITHUB_REPOSITORY" --base "$base" --state open \
            --limit 1000 --json number,headRefName,headRefOid,author,isCrossRepository \
            --jq "[.[] | select(.author.login == \"app/github-actions\" and .isCrossRepository == false and (.headRefName | startswith(\"$prefix\")))]")
        count=$(printf '%s' "$prs" | jq 'length')
        [ "$count" -le 1 ] || { echo 'Multiple dashboard feed PRs are open; resolve them first.' >&2; exit 1; }
        if [ "$count" -eq 1 ]; then
            branch=$(printf '%s' "$prs" | jq -r '.[0].headRefName')
            pr=$(printf '%s' "$prs" | jq -r '.[0].number')
            head=$(printf '%s' "$prs" | jq -r '.[0].headRefOid')
            git fetch origin "refs/heads/$branch:refs/remotes/origin/$branch"
            [ "$(git rev-parse "refs/remotes/origin/$branch")" = "$head" ] ||
                { echo 'The feed branch changed while preparing it.' >&2; exit 1; }
            git switch -c "$branch" "refs/remotes/origin/$branch"
            unexpected=$(git diff --name-only "origin/$base"...HEAD -- \
                . ':!apps/kbve/web/public/data/dashboard' ':!apps/kbve/web/public/data/platform')
            [ -z "$unexpected" ] ||
                { echo 'The feed PR contains changes outside the feed directories.' >&2; exit 1; }
            git merge --no-edit "origin/$base"
        else
            branch="$prefix$GITHUB_RUN_ID"
            pr=''
            head=''
            [ -z "$(git ls-remote --heads origin "refs/heads/$branch")" ] ||
                { echo 'The proposed feed branch already exists.' >&2; exit 1; }
            git switch -c "$branch" "origin/$base"
        fi
        {
            echo "branch=$branch"
            echo "pr=$pr"
            echo "head=$head"
        } >> "$GITHUB_OUTPUT"
        ;;
    publish)
        git add -- apps/kbve/web/public/data/dashboard apps/kbve/web/public/data/platform
        if ! git diff --cached --quiet -- apps/kbve/web/public/data/dashboard apps/kbve/web/public/data/platform; then
            git commit -m 'chore(dashboard-feeds): regenerate weekly feeds' -- \
                apps/kbve/web/public/data/dashboard apps/kbve/web/public/data/platform
        fi
        if [ -n "$FEED_PR" ]; then
            current=$(gh api "repos/$GITHUB_REPOSITORY/pulls/$FEED_PR" \
                --jq '[.state,.head.sha,.head.ref,.base.ref] | @tsv')
            [ "$current" = "$(printf 'open\t%s\t%s\t%s' "$FEED_HEAD" "$FEED_BRANCH" "$base")" ] ||
                { echo 'The feed PR was finalized or its branch changed; not pushing.' >&2; exit 1; }
        fi
        if [ -z "$FEED_PR" ] && git diff --quiet "origin/$base"...HEAD; then
            echo 'No feed updates to propose.'
            exit 0
        fi
        gh auth setup-git
        git push origin "HEAD:refs/heads/$FEED_BRANCH"
        report="Regeneration outcome: $FEEDS_OUTCOME. Run: $GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID. Failed feeds retain their previous data."
        if [ -z "$FEED_PR" ]; then
            gh pr create --repo "$GITHUB_REPOSITORY" --base "$base" --head "$FEED_BRANCH" \
                --draft --title 'chore(dashboard-feeds): regenerate weekly feeds' \
                --body "Weekly dashboard feed updates. Review the generated data and run required checks before merging. Related to #17559.

$report"
        else
            gh pr comment "$FEED_PR" --repo "$GITHUB_REPOSITORY" --body "$report"
        fi
        ;;
    *)
        echo 'Usage: weekly-branch.sh prepare|publish' >&2
        exit 2
        ;;
esac
