# Claude Code adapter

The plugin `SessionStart` hook injects the shared router. Canonical behavior remains in the skills; slash commands are discovery shortcuts only.

Use `${CLAUDE_PLUGIN_ROOT}` only for plugin-owned paths. Run Moon commands from the repository worktree. Ask for approval in conversation before invoking any publisher or other GitHub mutation.

For local testing, start Claude with:

```sh
claude --plugin-dir ./tools/agent/issues
```
