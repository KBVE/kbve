---
name: finish-issue
description: Commit, push, and open a traceable KBVE pull request for a verified implementation issue when the user asks to finish or create the PR.
---

# Finish a KBVE issue

Confirm relevant verification passed. Follow repository `AGENTS.md` for conventional commits, title validation, generated live documentation links, and a PR targeting `dev`. Use `Closes #<child>` only when the PR fully satisfies that child; otherwise use `Refs`. Never close the coordination parent directly and never add attribution trailers or generated-tool footers.

Capture `moon run commit:doclinks`, then render the handoff with `moon run agent-issues:pr-preview -- --issue <number> --title <title> --summary <summary> --verification <receipt.json> --doclinks <file>`. Add `--acceptance-reviewed` only after checking every criterion. Use `--partial` when the work must reference rather than close the ticket. Review the JSON before pushing or opening the PR.
