---
name: using-agent-issues
description: Route KBVE feature planning, GitHub issue-tree work, issue implementation, verification, and PR completion through the repository-owned agent issue workflow. Use for development requests that should become durable KBVE issues or that reference an existing implementation issue.
---

# KBVE issue workflow

Use GitHub Issues as durable state and repository files only as temporary draft inputs.

- Investigate with Moon before naming projects or tasks.
- Brainstorming, drafting, validation, rendering, and reconciliation are read-only by default.
- Never create or modify issues until the user has approved the complete rendered batch and its digest.
- Use `publish-issue-tree` for approved publication. Do not call GitHub directly from another planning skill.
- Implement one actionable child issue in an isolated worktree based on `origin/dev`; repository `AGENTS.md` remains authoritative.
- Derive KBVE links from the committed documentation index. Never invent a project or application URL.
- Keep parent coordination issues separate from implementation branches and PR close keywords.

Route requests to the narrowest lifecycle skill: brainstorm, draft, publish, refine, implement, update progress, verify, finish, or reconcile.

For runtime-specific mechanics, read [Claude Code](references/claude.md) or [Codex](references/codex.md) only when running in that environment.
