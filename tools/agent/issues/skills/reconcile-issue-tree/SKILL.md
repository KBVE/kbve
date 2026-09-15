---
name: reconcile-issue-tree
description: Read a published KBVE issue hierarchy and report duplicates, drift, missing relationships, stale tasks, or completion state without overwriting human changes.
---

# Reconcile a KBVE issue tree

Treat GitHub as durable state after publication. Compare stable identities, parent relationships, dependencies, PR state, and current Moon inventory. Report drift read-only by default. Human changes win; propose corrections and require explicit approval before modifying issues or closing a parent.
