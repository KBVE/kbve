---
name: implement-issue
description: Implement one actionable KBVE child issue using the repository's isolated Moon worktree workflow. Use when the user identifies or approves a specific issue for implementation.
---

# Implement a KBVE issue

Read the issue, its parent, dependencies, and acceptance criteria. Confirm it is actionable and does not silently expand scope. Follow repository `AGENTS.md`: branch from current `origin/dev` with `kbve.sh`, choose atomic for a single small commit and trunk for broader work, install dependencies, and use Moon tasks.

Hydrate LFS only for a named affected game. Keep the issue boundary intact; propose a follow-up ticket when new scope appears. Route completed code to `verify-issue`.
