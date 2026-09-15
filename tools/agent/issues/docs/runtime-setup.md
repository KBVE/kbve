# Runtime setup

## Claude Code

Run the repository plugin directly while developing:

```sh
claude --plugin-dir ./tools/agent/issues
```

The plugin manifest is `.claude-plugin/plugin.json`. `SessionStart` loads the shared workflow router on startup, clear, and compaction. Slash commands are available under the `agent-issues` namespace.

## Codex

Build both runtime packages into a new directory:

```sh
moon run agent-issues:package-plugins -- --output /tmp/kbve-agent-issues-package
```

Then inspect, install or update, and uninstall the packaged local marketplace:

```sh
moon run agent-issues:manage-codex-plugin -- \
  --package /tmp/kbve-agent-issues-package/codex --check
moon run agent-issues:manage-codex-plugin -- \
  --package /tmp/kbve-agent-issues-package/codex --install
moon run agent-issues:manage-codex-plugin -- \
  --package /tmp/kbve-agent-issues-package/codex --uninstall
```

The manager queries the current `codex plugin` command family and structured
plugin state. Before a write it prints the exact package, detected ownership,
and commands. It refuses a `kbve-local` marketplace registered from another
path, and uninstall removes that marketplace only when the package owns it.
Start a new Codex thread after installing or updating so discovery does not use
an earlier thread's cached plugin state.

Codex discovers the packaged canonical `skills/` tree from
`.codex-plugin/plugin.json`. The Codex package intentionally excludes Claude
hooks and commands. Claude's staged package lives at
`/tmp/kbve-agent-issues-package/claude/kbve-agent-issues` and can be exercised
with `claude --plugin-dir`.

## Development validation

```sh
moon run agent-issues:check
moon run agent-issues:render -- --file tools/agent/issues/tests/fixtures/minimal-plan.json
```

Validation and rendering are read-only. Publication is a separate explicit task and requires the exact digest from the approved preview:

```sh
moon run agent-issues:publish -- --file /tmp/plan.json --approved sha256:<digest>
```

The publisher performs authentication, label, assignee, project, duplicate, and conflict preflight before creating the parent and its native sub-issues.

Publishing to `kbve/5` requires GitHub CLI project authorization. If preflight reports a missing project scope, refresh it before rendering the final approval batch:

```sh
gh auth refresh -s project
```

Do not bypass project preflight or remove the configured project merely to make publication proceed.

## Execution lifecycle

Phase 3 keeps repository mutations under agent and user control while making the handoff deterministic:

```sh
moon run agent-issues:inspect-issue -- --issue 123 --kind trunk
moon run agent-issues:verify-issue -- --issue 123 --output /tmp/issue-123-verification.json
moon run commit:doclinks
# Save the emitted ## Docs block as /tmp/issue-123-doclinks.md.
moon run agent-issues:pr-preview -- --issue 123 \
  --title "feat(agent-issues): example" \
  --summary "Implement the approved issue." \
  --verification /tmp/issue-123-verification.json \
  --doclinks /tmp/issue-123-doclinks.md \
  --acceptance-reviewed
```

The inspector refuses parent, closed, and blocked issues. Verification executes only `moon run project:task` entries. PR previewing targets `dev`, validates the title, and uses `Closes` only after tasks pass and acceptance criteria are reviewed.

## Behavioral compatibility

`tests/behavior/scenarios.json` is the shared Claude and Codex acceptance
corpus. It covers brainstorming, read-only drafts, digest-bound publication,
partial-publication recovery, actionable-child implementation, direct answers,
and bounded subagents. Runtime-specific harnesses must consume these same
required and forbidden behaviors; they must not maintain a second policy set.

Static package, manifest, hook, installer, and behavior-contract checks run in
`agent-issues:check`. Authenticated clean-session transcripts remain a release
gate rather than a normal local test because they require runtime credentials.
