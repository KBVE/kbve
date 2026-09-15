---
name: verify-issue
description: Verify a KBVE implementation against its issue acceptance criteria using declared Moon tasks and repository-specific checks.
---

# Verify a KBVE issue

Map every acceptance criterion to observable evidence. Run the issue's declared Moon tasks and applicable repository-specific checks, including generated-content sync, LFS validation, or Unreal checks when relevant. Report exact commands and outcomes. Do not claim completion for untested criteria; distinguish failures from checks that could not run.

Use `moon run agent-issues:verify-issue -- --issue <number> --output <temporary-receipt.json>` for generated issues. It executes only declared, fully-qualified Moon targets and writes a new receipt without overwriting an existing file. Review acceptance criteria separately; passing tasks alone do not mark them complete.
