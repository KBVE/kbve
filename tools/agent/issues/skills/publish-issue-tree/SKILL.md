---
name: publish-issue-tree
description: Publish an approved KBVE issue-plan batch idempotently after validating the exact approval digest. Use only when the user explicitly asks to create or update the displayed tickets.
---

# Publish an approved issue tree

Publication is an external write. Confirm the user approved the complete current preview and exact digest. Re-render when the plan, documentation index, base state, labels, or requested batch changed.

Use only the deterministic `agent-issues:publish` task once it exists and pass the approved digest. Never substitute ad hoc `gh issue create` calls. Stop on unavailable capabilities or conflicts and preserve partial receipts. This initial package intentionally provides no publisher; report that Phase 1 supports preview only.
