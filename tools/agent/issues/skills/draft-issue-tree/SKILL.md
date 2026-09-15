---
name: draft-issue-tree
description: Convert an agreed KBVE design into a machine-readable parent and child issue plan with bounded scope and verification. This skill is read-only and does not publish tickets.
---

# Draft a KBVE issue tree

Create one coordination parent and independently reviewable child issues using `schemas/issue-plan.schema.json`. Use real Moon project IDs and fully qualified task targets. Every child needs explicit boundaries, measurable acceptance criteria, verification, and dependencies.

Write drafts outside the repository unless the user requests a tracked fixture. Validate with `moon run agent-issues:validate -- --file <plan.json>`, then render with `moon run agent-issues:render -- --file <plan.json>`. Show the complete preview and digest. Do not publish.
