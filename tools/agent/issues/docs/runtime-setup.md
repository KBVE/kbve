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

Phase 1 is read-only: it validates and renders approval previews but cannot publish issues.
