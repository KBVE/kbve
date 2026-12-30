#!/usr/bin/env bash
# Regenerates the dashboard feeds the weekly run covers: deps, releases,
# security, kanban and platform, then the site's own platform-feed script.
# Writes into apps/kbve/web/public/data and nothing else: it commits and
# pushes nothing.
#
# Usage: moon run dashboard-feeds:regenerate
#
# On GitLab a pipeline schedule (DASHBOARD_FEEDS=weekly) ran this on a private
# runner, reset to the default branch's tip, then committed what changed to one
# fixed branch and opened a merge request that merged itself. Nothing
# schedules it on GitHub yet and no workflow is added; a workflow that commits
# the result would do it as github-actions[bot]
# (41898282+github-actions[bot]@users.noreply.github.com).
#
# Needs a full clone with its tags, pnpm, cargo-audit, uv, node, moon, and
# tools/release-watch, which platform asks for the pins. kanban reads this
# repository's issues through the GitHub API: GH_TOKEN or GITHUB_TOKEN when
# set, else anonymous, else gh.
#
# ci-health and activity are left out on purpose: activity would publish
# commit messages and who wrote them, and ci-health the branch each failing
# run was on. They stay `moon run dashboard-feeds:ci-health` and `:activity`,
# for whoever decides to publish them. kanban is in: the titles and labels of
# this public tracker, which the board links back to. security is in: the page
# was already public, and frozen it kept claiming vulnerabilities after most
# were fixed, which misleads worse than the current list discloses.
set -u

cd "$(git rev-parse --show-toplevel)" || exit 1

# releases counts the commits since each tag, and platform replays the history.
[ "$(git rev-parse --is-shallow-repository)" = false ] ||
    { echo "regenerate: this clone is shallow; run git fetch --unshallow --tags" >&2; exit 1; }
[ -n "$(git tag --list)" ] ||
    { echo "regenerate: this clone has no tags, so every project would read as never released; run git fetch --tags" >&2; exit 1; }

# pnpm outdated compares against what is installed, not the lockfile.
pnpm install --frozen-lockfile --ignore-scripts || exit 1

# A feed that fails keeps last week's copy; the rest still land, and the run
# is red at the end.
failed=''
uv run --no-project python tools/dashboard-feeds/feeds.py deps releases security kanban platform || failed=' feeds'
# Pin history, support windows and page dates for kbve.com/application: the
# site's image has no git history or network to read them itself.
node apps/kbve/web/scripts/platform-feed.ts || failed="$failed platform-feed"

# A write cut short leaves its temporary file where the site would serve it.
find apps/kbve/web/public/data -name '*.tmp' -delete

[ -z "$failed" ] || { echo "failed:$failed" >&2; exit 1; }
