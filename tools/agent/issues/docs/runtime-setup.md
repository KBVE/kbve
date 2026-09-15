# Runtime setup

## Claude Code

Run the repository plugin directly while developing:

```sh
claude --plugin-dir ./tools/agent/issues
```

The plugin manifest is `.claude-plugin/plugin.json`. `SessionStart` loads the shared workflow router on startup, clear, and compaction. Slash commands are available under the `agent-issues` namespace.

## Codex

Inspect the locally installed CLI before installation because plugin commands may change:

```sh
codex plugin --help
codex plugin add ./tools/agent/issues
```

Codex discovers the canonical `skills/` tree from `.codex-plugin/plugin.json`. The Codex manifest intentionally contains no Claude hook declaration.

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
